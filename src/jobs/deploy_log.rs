use laravel::db;
use laravel::model::update;

use crate::actions::deployments::lock_in;
use crate::models::DeploymentStatus;

const MASK: &str = "********";

/// The log of one running deployment: saved at every step so the page can follow along, and
/// stripped of secrets whenever it is read.
pub struct DeployLog {
    deployment_id: u64,
    text: String,
    secrets: Vec<String>,
}

impl DeployLog {
    pub fn new(deployment_id: u64, mut secrets: Vec<String>) -> Self {
        // Longest first, so a secret containing another is masked whole.
        secrets.sort_by_key(|secret| std::cmp::Reverse(secret.len()));
        Self {
            deployment_id,
            text: String::new(),
            secrets,
        }
    }

    pub async fn step(&mut self, message: impl AsRef<str>) {
        self.output(&format!("==> {}", message.as_ref()));
        self.save().await;
    }

    pub fn output(&mut self, output: &str) {
        let output = output.trim_end();
        if !output.is_empty() {
            self.text.push_str(output);
            self.text.push('\n');
        }
    }

    pub fn redact(&self, text: &str) -> String {
        let mut text = self
            .secrets
            .iter()
            .fold(text.to_string(), |text, secret| text.replace(secret, MASK));
        // MySQL and MariaDB print a password they generated themselves, which we cannot know.
        if text.contains("GENERATED ROOT PASSWORD:") {
            text = text
                .lines()
                .map(|line| match line.split_once("GENERATED ROOT PASSWORD:") {
                    Some((before, _)) => format!("{before}GENERATED ROOT PASSWORD: {MASK}"),
                    None => line.to_string(),
                })
                .collect::<Vec<_>>()
                .join("\n");
        }
        text
    }

    pub fn contents(&self) -> String {
        self.redact(&self.text)
    }

    pub fn replace_heading(&mut self, from: &str, to: &str) {
        self.text = self.text.replacen(from, to, 1);
    }

    async fn save(&self) {
        let logs = self.contents();
        let saved = db::transaction_with_attempts(3, async |_| {
            // Cancelled too, so the user sees how undoing the rollout went...
            let writable = [DeploymentStatus::Running, DeploymentStatus::Cancelled];
            if let Some(mut deployment) = lock_in(self.deployment_id, &writable).await? {
                update!(deployment {
                    logs: Some(logs.clone())
                })
                .await?;
            }
            Ok(())
        })
        .await;
        if let Err(error) = saved {
            tracing::warn!(deployment_id = self.deployment_id, %error, "could not save deployment progress");
        }
    }
}
