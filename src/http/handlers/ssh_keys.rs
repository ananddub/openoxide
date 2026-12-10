use laravel::auth::Authenticated;
use laravel::http::Json;
use laravel::inertia::{self, Page, props};
use laravel::model::create;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::events::AuditRecorded;
use crate::http::dto::ssh_keys::{GenerateSshKey, GeneratedKeyPair, StoreSshKey};
use crate::models::{Server, SshKey, SshKeyPolicy, User};

pub async fn generate(
    Authenticated(_user): Authenticated<User>,
    Valid(body): Valid<GenerateSshKey>,
) -> laravel::Result<Json<GeneratedKeyPair>> {
    let key_type = if body.key_type.eq_ignore_ascii_case("rsa") {
        "rsa"
    } else {
        "ed25519"
    };

    let (private_key, public_key) = os::ssh::generate_keypair(key_type)
        .map_err(|e| laravel::Error::msg(format!("Failed to generate SSH keypair: {e}")))?;

    Ok(Json(GeneratedKeyPair {
        private_key,
        public_key,
    }))
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let keys = SshKey::query()
        .filter(SshKey::user_id.eq(user.id) & SshKey::is_local.is_null())
        .order_by(SshKey::id.desc())
        .get()
        .await?;

    Ok(inertia::render("SshKeys", props! { keys => keys }))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<StoreSshKey>,
) -> laravel::Result<Redirect> {
    let (private_key, raw_public_key) = match form.private_key.clone() {
        Some(private_key) if !form.generate => (private_key, form.public_key.clone().unwrap_or_default()),
        _ => os::ssh::generate_keypair("ed25519")
            .map_err(|e| laravel::Error::msg(format!("Failed to generate SSH keypair: {e}")))?,
    };

    let (public_key, fingerprint) = match os::ssh::inspect_keypair(&private_key, &raw_public_key) {
        Ok(inspected) => inspected,
        Err(error) => invalid!(private_key => format!("Invalid SSH key: {error}")),
    };

    if SshKey::query()
        .filter(SshKey::user_id.eq(user.id) & SshKey::fingerprint.eq(&fingerprint))
        .exists()
        .await?
    {
        invalid!(name => "This SSH key is already saved.");
    }

    create!(SshKey {
        user_id: user.id,
        name: &form.name,
        public_key: &public_key,
        private_key_encrypted: &private_key,
        fingerprint: Some(fingerprint),
    })
    .await?;

    AuditRecorded::emit(
        &user,
        "ssh_key.created",
        "infrastructure",
        "ssh_key",
        Some(&form.name),
        None,
    )
    .await;

    Ok(redirect!(index).with("status", "SSH key saved."))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, key: SshKey) -> laravel::Result<Redirect> {
    user.authorize(SshKeyPolicy::delete, &key).await?;
    let servers = Server::query()
        .filter(Server::ssh_key_id.eq(Some(key.id)))
        .count()
        .await?;
    if servers > 0 {
        let message = format!("Delete failed: {servers} server(s) still use this key.");
        return Ok(redirect!(index).with("status", message));
    }
    let name = key.name.clone();
    key.delete().await?;

    AuditRecorded::emit(&user, "ssh_key.deleted", "infrastructure", "ssh_key", Some(&name), None).await;

    Ok(redirect!(index).with("status", "SSH key deleted."))
}
