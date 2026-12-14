#[laravel::input]
#[validate(authenticated)]
pub struct SavePanelBackup {
    #[validate(required)]
    pub destination_id: u64,
    #[validate(max_length(120))]
    pub prefix: Option<String>,
    #[validate(required, max_length(64))]
    pub cron_expression: String,
    #[validate(required, between(0, 365))]
    pub keep_latest: i32,
    pub enabled: bool,
    pub include_app_key: bool,
}
