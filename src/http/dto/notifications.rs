use serde::Serialize;

use crate::services::notifications::NotificationChannelConfig;

use crate::models::NotificationChannel;

/// A channel with the settings its edit form shows. Secrets stay on the server.
#[derive(Serialize)]
pub struct NotificationChannelView {
    #[serde(flatten)]
    pub channel: NotificationChannel,
    pub config: NotificationChannelConfig,
    /// Which secrets are saved, so the form can offer "leave blank to keep".
    pub secrets_set: Vec<&'static str>,
}

impl From<NotificationChannel> for NotificationChannelView {
    fn from(channel: NotificationChannel) -> Self {
        let config = channel.config_encrypted.redacted();
        let secrets_set = channel.config_encrypted.secrets_set();
        Self {
            channel,
            config,
            secrets_set,
        }
    }
}

#[laravel::input]
pub struct StoreNotificationChannel {
    #[validate(required, max_length(120))]
    pub name: String,
    #[validate(required)]
    pub kind: String,
    #[serde(default)]
    pub is_default: bool,
    pub config: NotificationChannelConfig,
}

#[laravel::input]
pub struct UpdateNotificationChannel {
    #[validate(required, max_length(120))]
    pub name: String,
    #[validate(required)]
    pub kind: String,
    #[serde(default)]
    pub is_default: bool,
    pub config: NotificationChannelConfig,
}

#[laravel::input]
#[validate(authenticated)]
pub struct TestNotificationChannelInput {
    #[validate(required)]
    pub kind: String,
    /// A saved channel whose secrets fill the ones left blank.
    pub channel_id: Option<u64>,
    pub config: NotificationChannelConfig,
}

unique_name_per_user!(
    StoreNotificationChannel,
    NotificationChannel,
    "notification_channel",
    "A notification channel with this name already exists."
);

unique_name_per_user!(
    UpdateNotificationChannel,
    NotificationChannel,
    "notification_channel",
    "A notification channel with this name already exists."
);
