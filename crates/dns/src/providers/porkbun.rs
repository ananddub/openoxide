use async_trait::async_trait;
use serde_json::{Value, json};

use crate::http::{Api, rows, text};
use crate::name::{relative, split_priority};
use crate::{Provider, Record, RecordInput, Result, Zone};

const MINIMUM_TTL: u32 = 600;

pub(crate) struct Porkbun {
    api: Api,
    key: String,
    secret: String,
}

impl Porkbun {
    pub fn new(key: String, secret: String, endpoint: Option<&str>) -> Result<Self> {
        let api = Api::new("Porkbun", "https://api.porkbun.com/api/json/v3", endpoint)?;
        Ok(Self { api, key, secret })
    }

    async fn call(&self, path: &str, mut payload: Value) -> Result<Value> {
        payload["apikey"] = json!(self.key);
        payload["secretapikey"] = json!(self.secret);
        let body = self.api.send(self.api.post(path).json(&payload)).await?;
        if body["status"] != "SUCCESS" {
            return Err(self.api.error(text(&body["message"])));
        }
        Ok(body)
    }
}

fn payload(zone_id: &str, record: &RecordInput) -> Value {
    let mut body = json!({
        "name": relative(&record.name, zone_id),
        "type": record.record_type,
        "content": record.content.trim(),
        "ttl": record.ttl.unwrap_or(MINIMUM_TTL).max(MINIMUM_TTL),
    });
    if matches!(record.record_type.as_str(), "MX" | "SRV") {
        let (priority, content) = split_priority(&record.content);
        body["content"] = json!(content);
        if let Some(priority) = priority {
            body["prio"] = json!(priority);
        }
    }
    body
}

#[async_trait]
impl Provider for Porkbun {
    async fn test_connection(&self) -> Result<()> {
        self.call("/ping", json!({})).await?;
        Ok(())
    }

    async fn list_zones(&self) -> Result<Vec<Zone>> {
        let body = self.call("/domain/listAll", json!({})).await?;
        Ok(rows(&body["domains"])
            .iter()
            .map(|row| Zone {
                id: text(&row["domain"]),
                name: text(&row["domain"]),
            })
            .collect())
    }

    async fn list_records(&self, zone_id: &str) -> Result<Vec<Record>> {
        let body = self.call(&format!("/dns/retrieve/{zone_id}"), json!({})).await?;
        Ok(rows(&body["records"])
            .iter()
            .map(|row| {
                let record_type = text(&row["type"]);
                let mut content = text(&row["content"]);
                let priority = text(&row["prio"]);
                if matches!(record_type.as_str(), "MX" | "SRV") && !priority.is_empty() {
                    content = format!("{priority} {content}");
                }
                Record {
                    id: text(&row["id"]),
                    name: text(&row["name"]),
                    ttl: text(&row["ttl"]).parse().unwrap_or(MINIMUM_TTL),
                    proxied: None,
                    note: None,
                    record_type,
                    content,
                }
            })
            .collect())
    }

    async fn create_record(&self, zone_id: &str, record: &RecordInput) -> Result<()> {
        self.call(&format!("/dns/create/{zone_id}"), payload(zone_id, record))
            .await?;
        Ok(())
    }

    async fn update_record(&self, zone_id: &str, record_id: &str, record: &RecordInput) -> Result<()> {
        let path = format!("/dns/edit/{zone_id}/{record_id}");
        self.call(&path, payload(zone_id, record)).await?;
        Ok(())
    }

    async fn delete_record(&self, zone_id: &str, record_id: &str) -> Result<()> {
        self.call(&format!("/dns/delete/{zone_id}/{record_id}"), json!({}))
            .await?;
        Ok(())
    }
}
