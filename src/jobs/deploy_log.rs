use std::time::{Duration, Instant};

use laravel::model::update;

use crate::events::DeploymentLogAppended;
use crate::models::{Deployment, DeploymentStatus};
use crate::services::log_files::{self, LogKind};

const MASK: &str = "********";
const FLUSH_EVERY: Duration = Duration::from_millis(250);
const FLUSH_BYTES: usize = 4096;

/// The log of one running deployment: saved at every step so the page can follow along, and
/// stripped of secrets whenever it is read.
pub struct DeployLog {
    deployment_id: u64,
    text: String,
    /// Live output of a line still being written; only whole lines reach `text`, so a secret
    /// is never cut in half by a flush.
    partial: String,
    secrets: Vec<String>,
    user_id: Option<u64>,
    /// How much of the redacted text subscribers already have.
    sent: usize,
    unflushed: usize,
    last_flush: Instant,
}

impl DeployLog {
    pub fn new(deployment_id: u64, mut secrets: Vec<String>) -> Self {
        // Longest first, so a secret containing another is masked whole.
        secrets.sort_by_key(|secret| std::cmp::Reverse(secret.len()));
        Self {
            deployment_id,
            text: String::new(),
            partial: String::new(),
            secrets,
            user_id: None,
            sent: 0,
            unflushed: 0,
            last_flush: Instant::now(),
        }
    }

    /// Broadcasts new text to this user's dashboard as it is saved.
    pub fn for_user(mut self, user_id: u64) -> Self {
        self.user_id = Some(user_id);
        self
    }

    pub async fn step(&mut self, message: impl AsRef<str>) {
        self.output(&format!("==> {}", message.as_ref()));
        self.flush().await;
    }

    pub fn output(&mut self, output: &str) {
        self.settle_partial();
        self.push_line(output);
    }

    fn push_line(&mut self, line: &str) {
        let line = line.trim_end();
        if !line.is_empty() {
            self.text.push_str(line);
            self.text.push('\n');
            self.unflushed += line.len() + 1;
        }
    }

    /// Appends a raw chunk of command output and saves it once enough has gathered or enough
    /// time has passed.
    pub async fn output_live(&mut self, chunk: &str) {
        self.partial.push_str(chunk);
        if let Some(end) = self.partial.rfind('\n') {
            let lines: String = self.partial.drain(..=end).collect();
            for line in lines.lines() {
                self.push_line(line);
            }
        }
        if self.unflushed >= FLUSH_BYTES || (self.unflushed > 0 && self.last_flush.elapsed() >= FLUSH_EVERY) {
            self.flush().await;
        }
    }

    fn settle_partial(&mut self) {
        if !self.partial.is_empty() {
            let rest = std::mem::take(&mut self.partial);
            self.push_line(&rest);
        }
    }

    /// Saves everything so far and broadcasts what subscribers have not seen.
    pub async fn flush(&mut self) {
        self.settle_partial();
        self.save().await;
        self.last_flush = Instant::now();
        self.unflushed = 0;

        let contents = self.contents();
        if let Some(user_id) = self.user_id
            && contents.len() > self.sent
            && contents.is_char_boundary(self.sent)
        {
            let event = DeploymentLogAppended {
                user_id,
                deployment_id: self.deployment_id,
                offset: self.sent,
                text: contents[self.sent..].to_string(),
            };
            if let Err(error) = event.dispatch().await {
                tracing::warn!(deployment_id = self.deployment_id, %error, "could not broadcast deployment log");
            }
        }
        self.sent = contents.len();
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
        // Cancelled too, so the user sees how undoing the rollout went...
        let writable = [DeploymentStatus::Running, DeploymentStatus::Cancelled];
        let saved = async {
            let Some(mut deployment) = Deployment::find(self.deployment_id).await? else {
                return Ok(());
            };
            if writable.contains(&deployment.status) {
                store(&mut deployment, &self.contents()).await?;
            }
            Ok::<_, laravel::Error>(())
        }
        .await;
        if let Err(error) = saved {
            tracing::warn!(deployment_id = self.deployment_id, %error, "could not save deployment progress");
        }
    }
}

/// Writes the deployment's log file and records its path the first time.
pub async fn store(deployment: &mut Deployment, logs: &str) -> laravel::Result<()> {
    let path = LogKind::Deployment.path(deployment.id);
    log_files::write(&path, logs).await?;
    if deployment.log_path.is_none() {
        update!(deployment {
            log_path: Some(path.as_str()),
        })
        .await?;
    }
    Ok(())
}
