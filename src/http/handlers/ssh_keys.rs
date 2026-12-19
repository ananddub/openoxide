use laravel::auth::Authenticated;
use laravel::http::Json;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::events::AuditRecorded;
use crate::http::dto::ssh_keys::{GenerateSshKey, GeneratedKeyPair, SshKeyDetails, StoreSshKey, UpdateSshKey};
use crate::models::{GitProvider, Server, SshKey, SshKeyPolicy, User, Workspace};

// The RSA prime search is CPU-bound and would stall the async workers.
async fn generate_keypair(key_type: &'static str) -> laravel::Result<(String, String)> {
    tokio::task::spawn_blocking(move || os::ssh::generate_keypair(key_type))
        .await
        .map_err(|e| laravel::Error::msg(format!("Failed to generate SSH keypair: {e}")))?
        .map_err(|e| laravel::Error::msg(format!("Failed to generate SSH keypair: {e}")))
}

pub async fn generate(
    Authenticated(_user): Authenticated<User>,
    Valid(body): Valid<GenerateSshKey>,
) -> laravel::Result<Json<GeneratedKeyPair>> {
    let key_type = match body.key_type.to_ascii_lowercase().as_str() {
        "ed25519" => "ed25519",
        _ => "rsa2048",
    };

    let (private_key, public_key) = generate_keypair(key_type).await?;

    Ok(Json(GeneratedKeyPair {
        private_key,
        public_key,
    }))
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let workspace = Workspace::active(&user).await?;
    let scope = workspace.scope();
    let keys = SshKey::query()
        .filter(crate::in_workspace!(SshKey, scope) & SshKey::is_local.is_null())
        .order_by(SshKey::id.desc())
        .get()
        .await?;

    Ok(inertia::render("SshKeys", props! { keys => keys }))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<StoreSshKey>,
) -> laravel::Result<Redirect> {
    let workspace = Workspace::active(&user).await?;
    let scope = workspace.scope();
    let (private_key, raw_public_key) = match form.private_key.clone() {
        Some(private_key) if !form.generate => (private_key, form.public_key.clone().unwrap_or_default()),
        _ => generate_keypair("rsa2048").await?,
    };

    let (public_key, fingerprint) = match os::ssh::inspect_keypair(&private_key, &raw_public_key) {
        Ok(inspected) => inspected,
        Err(error) => invalid!(private_key => format!("Invalid SSH key: {error}")),
    };

    if SshKey::query()
        .filter(crate::in_workspace!(SshKey, scope) & SshKey::fingerprint.eq(&fingerprint))
        .exists()
        .await?
    {
        invalid!(name => "This SSH key is already saved.");
    }

    create!(SshKey {
        user_id: user.id,
        workspace_id: Some(workspace.id()),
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

pub async fn show(Authenticated(user): Authenticated<User>, key: SshKey) -> laravel::Result<Json<SshKeyDetails>> {
    user.authorize(SshKeyPolicy::view, &key).await?;

    Ok(Json(SshKeyDetails {
        id: key.id,
        name: key.name.clone(),
        public_key: key.public_key.clone(),
        private_key: key.private_key_encrypted.to_string(),
        fingerprint: key.fingerprint.clone(),
    }))
}

/// The algorithm and base64 body of an OpenSSH public key, ignoring the comment.
fn key_material(public_key: &str) -> Vec<&str> {
    public_key.split_whitespace().take(2).collect()
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    mut key: SshKey,
    Valid(form): Valid<UpdateSshKey>,
) -> laravel::Result<Redirect> {
    let workspace = Workspace::active(&user).await?;
    let scope = workspace.scope();
    user.authorize(SshKeyPolicy::update, &key).await?;

    let new_private = form.private_key.as_deref().map(str::trim).filter(|k| !k.is_empty());
    let new_public = form.public_key.as_deref().map(str::trim).filter(|k| !k.is_empty());

    if new_private.is_some() || new_public.is_some() {
        let current_private = key.private_key_encrypted.to_string();
        let private_key = new_private.unwrap_or(current_private.as_str());
        // Replacing only the private key re-derives the public key unless one is supplied.
        let requested_public = new_public.unwrap_or("");

        let (public_key, fingerprint) = match os::ssh::inspect_keypair(private_key, requested_public) {
            Ok(inspected) => inspected,
            Err(error) => invalid!(private_key => format!("Invalid SSH key: {error}")),
        };

        let derived = match os::ssh::inspect_keypair(private_key, "") {
            Ok((derived, _)) => derived,
            Err(error) => invalid!(private_key => format!("Invalid SSH key: {error}")),
        };
        if key_material(&derived) != key_material(&public_key) {
            invalid!(public_key => "The public key does not match the private key.");
        }

        if SshKey::query()
            .filter(crate::in_workspace!(SshKey, scope) & SshKey::fingerprint.eq(&fingerprint) & SshKey::id.ne(key.id))
            .exists()
            .await?
        {
            invalid!(private_key => "This SSH key is already saved.");
        }

        update!(key {
            name: &form.name,
            public_key: &public_key,
            private_key_encrypted: private_key,
            fingerprint: Some(fingerprint),
        })
        .await?;
    } else {
        update!(key { name: &form.name }).await?;
    }

    AuditRecorded::emit(
        &user,
        "ssh_key.updated",
        "infrastructure",
        "ssh_key",
        Some(&form.name),
        None,
    )
    .await;

    Ok(redirect!(index).with("status", "SSH key updated."))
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
    let providers = GitProvider::query()
        .filter(GitProvider::ssh_key_id.eq(Some(key.id)))
        .count()
        .await?;
    if providers > 0 {
        let message = format!("Delete failed: {providers} Git provider(s) still use this key.");
        return Ok(redirect!(index).with("status", message));
    }
    let name = key.name.clone();
    key.delete().await?;

    AuditRecorded::emit(&user, "ssh_key.deleted", "infrastructure", "ssh_key", Some(&name), None).await;

    Ok(redirect!(index).with("status", "SSH key deleted."))
}
