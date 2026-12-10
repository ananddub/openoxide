use crate::models::MailProvider;

fn default_kind() -> String {
    "smtp".to_string()
}

fn default_port() -> i32 {
    587
}

fn default_encryption() -> String {
    "starttls".to_string()
}

#[laravel::input]
pub struct StoreMailProvider {
    #[validate(required, max_length(120))]
    pub name: String,
    #[serde(default = "default_kind")]
    pub kind: String,
    pub smtp_host: Option<String>,
    #[serde(default = "default_port")]
    pub smtp_port: i32,
    pub username: Option<String>,
    pub password: Option<String>,
    pub api_key: Option<String>,
    #[serde(default = "default_encryption")]
    pub encryption: String,
    #[validate(required, max_length(200))]
    pub from_address: String,
    pub from_name: Option<String>,
    pub to_addresses: Option<String>,
    #[serde(default)]
    pub is_default: bool,
}

#[laravel::input]
pub struct UpdateMailProvider {
    #[validate(required, max_length(120))]
    pub name: String,
    #[serde(default = "default_kind")]
    pub kind: String,
    pub smtp_host: Option<String>,
    #[serde(default = "default_port")]
    pub smtp_port: i32,
    pub username: Option<String>,
    pub password: Option<String>,
    pub api_key: Option<String>,
    #[serde(default = "default_encryption")]
    pub encryption: String,
    #[validate(required, max_length(200))]
    pub from_address: String,
    pub from_name: Option<String>,
    pub to_addresses: Option<String>,
    #[serde(default)]
    pub is_default: bool,
}

#[laravel::input]
#[validate(authenticated)]
pub struct TestMailProviderInput {
    #[serde(default = "default_kind")]
    pub kind: String,
    pub smtp_host: Option<String>,
    #[serde(default = "default_port")]
    pub smtp_port: i32,
    pub username: Option<String>,
    pub password: Option<String>,
    pub api_key: Option<String>,
    pub from_address: Option<String>,
    pub to_addresses: Option<String>,
}

unique_name_per_user!(
    StoreMailProvider,
    MailProvider,
    "mail_provider",
    "A mail provider with this name already exists."
);

unique_name_per_user!(
    UpdateMailProvider,
    MailProvider,
    "mail_provider",
    "A mail provider with this name already exists."
);
