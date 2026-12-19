use laravel::auth::{Authenticatable, RememberToken};
use laravel::hash::{Password, PasswordHash};
use laravel::model::{Faker, IntoCreate, create, factory, model, update};
use laravel::str;
use laravel::time::Timestamp;

use crate::config::servers::Servers;
use crate::models::Workspace;

#[model]
#[derive(Authenticatable)]
pub struct User {
    pub id: u64,
    pub name: String,
    pub email: String,
    pub avatar: Option<String>,
    pub active_workspace_id: Option<u64>,
    pub email_verified_at: Option<Timestamp>,
    #[serde(skip)]
    pub password: PasswordHash,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// The installer's stand-in for the owner, so this machine can be set up before anyone signs up.
/// `.invalid` is reserved, so it never belongs to a real person.
pub const RESERVED_OWNER_EMAIL: &str = "installer@openoxide.invalid";

impl User {
    pub async fn has_account() -> laravel::Result<bool> {
        User::query()
            .filter(User::email.ne(RESERVED_OWNER_EMAIL))
            .exists()
            .await
    }

    /// Creates the stand-in on a panel without any users. Nobody knows its password.
    pub async fn reserve_owner() -> laravel::Result<()> {
        if User::query().exists().await? {
            return Ok(());
        }
        let user = create!(User {
            name: "Installer",
            email: RESERVED_OWNER_EMAIL,
            password: str::password(40),
        })
        .await?;
        Workspace::open_personal(&user).await?;
        Ok(())
    }

    /// The first account takes over the stand-in, and with it everything the installer set up.
    pub async fn register(name: &str, email: &str, password: &Password) -> laravel::Result<User> {
        let reserved = User::query()
            .filter(User::email.eq(RESERVED_OWNER_EMAIL))
            .first()
            .await?;
        let Some(mut user) = reserved else {
            let user = create!(User {
                name: name,
                email: email,
                password: password,
            })
            .await?;
            Workspace::open_personal(&user).await?;
            return Ok(user);
        };
        update!(user {
            name: name,
            email: email,
            password: password,
            created_at: laravel::now(),
        })
        .await?;
        Workspace::take_over_personal(&user).await?;
        Ok(user)
    }

    /// Only the instance owner may change the installation: the configured Host owner, else the
    /// first account registered.
    pub async fn is_panel_admin(&self) -> laravel::Result<bool> {
        if let Some(owner) = laravel::config().section::<Servers>().current_host_owner_id {
            return Ok(self.id == owner);
        }
        let first = User::query().order_by(User::id.asc()).first().await?;
        Ok(first.is_some_and(|first| first.id == self.id))
    }
}

#[factory(User)]
pub struct UserFactory;

impl UserFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<User> {
        create!(User {
            name: fake.name(),
            email: fake.unique().email(),
            email_verified_at: laravel::now(),
            password: "password",
        })
    }

    pub fn unverified(self) -> Self {
        self.state(|user, _| user.email_verified_at(None::<Timestamp>))
    }
}

impl From<&User> for laravel::mail::Address {
    fn from(user: &User) -> Self {
        laravel::mail::Address::new(&user.email).with_name(&user.name)
    }
}
