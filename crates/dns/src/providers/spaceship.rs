use async_trait::async_trait;
use reqwest::RequestBuilder;
use serde_json::{Value, json};

use crate::http::{Api, rows, text};
use crate::name::{fqdn, relative, split_priority, unquote_txt};
use crate::{Provider, Record, RecordInput, Result, Zone};

const DEFAULT_TTL: u32 = 3600;

/// Spaceship has no record ids, so an id here is `label:TYPE:value`.
pub(crate) struct Spaceship {
    api: Api,
    key: String,
    secret: String,
}

impl Spaceship {
    pub fn new(key: String, secret: String, endpoint: Option<&str>) -> Result<Self> {
        let api = Api::new("Spaceship", "https://spaceship.dev/api", endpoint)?;
        Ok(Self { api, key, secret })
    }

    async fn send(&self, request: RequestBuilder) -> Result<Value> {
        let request = request
            .header("X-API-Key", &self.key)
            .header("X-API-Secret", &self.secret);
        self.api.send(request).await
    }

    async fn paged(&self, path: &str) -> Result<Vec<Value>> {
        let mut all = Vec::new();
        loop {
            let request = self.api.get(path).query(&[("take", 100), ("skip", all.len())]);
            let body = self.send(request).await?;
            let batch = rows(&body["items"]);
            all.extend_from_slice(batch);
            if batch.len() < 100 || all.len() as u64 >= body["total"].as_u64().unwrap_or(0) {
                return Ok(all);
            }
        }
    }

    async fn save(&self, zone_id: &str, force: bool, item: Value) -> Result<()> {
        let request = self.api.put(&format!("/v1/dns/records/{zone_id}"));
        self.send(request.json(&json!({ "force": force, "items": [item] })))
            .await?;
        Ok(())
    }
}

/// The value lives in a different field for each record type.
fn fill(item: &mut Value, record_type: &str, content: &str) {
    let content = content.trim();
    match record_type {
        "A" | "AAAA" => item["address"] = json!(content),
        "CNAME" => item["cname"] = json!(content),
        "NS" => item["nameserver"] = json!(content),
        "TXT" => item["value"] = json!(unquote_txt(content)),
        "MX" => {
            let (priority, host) = split_priority(content);
            item["exchange"] = json!(host);
            item["preference"] = json!(priority.unwrap_or(10));
        }
        _ => item["value"] = json!(content),
    }
}

fn value_of(record_type: &str, item: &Value) -> String {
    match record_type {
        "A" | "AAAA" => text(&item["address"]),
        "CNAME" => text(&item["cname"]),
        "NS" => text(&item["nameserver"]),
        "MX" => match item["preference"].as_u64() {
            Some(preference) => format!("{preference} {}", text(&item["exchange"])),
            None => text(&item["exchange"]),
        },
        _ => text(&item["value"]),
    }
}

fn item(zone_id: &str, record: &RecordInput) -> Value {
    let label = match relative(&record.name, zone_id) {
        "" => "@",
        label => label,
    };
    let ttl = record.ttl.filter(|ttl| *ttl >= 60).unwrap_or(DEFAULT_TTL);
    let mut item = json!({ "type": record.record_type, "name": label, "ttl": ttl });
    fill(&mut item, &record.record_type, &record.content);
    item
}

fn id_of(item: &Value) -> String {
    let record_type = text(&item["type"]);
    let value = value_of(&record_type, item);
    format!("{}:{record_type}:{value}", text(&item["name"]))
}

#[async_trait]
impl Provider for Spaceship {
    async fn test_connection(&self) -> Result<()> {
        self.send(self.api.get("/v1/domains").query(&[("take", 1), ("skip", 0)]))
            .await?;
        Ok(())
    }

    async fn list_zones(&self) -> Result<Vec<Zone>> {
        Ok(self
            .paged("/v1/domains")
            .await?
            .iter()
            .map(|row| text(&row["name"]))
            .filter(|name| !name.is_empty())
            .map(|name| Zone { id: name.clone(), name })
            .collect())
    }

    async fn list_records(&self, zone_id: &str) -> Result<Vec<Record>> {
        let items = self.paged(&format!("/v1/dns/records/{zone_id}")).await?;
        Ok(items
            .iter()
            .map(|row| {
                let record_type = text(&row["type"]);
                Record {
                    id: id_of(row),
                    content: value_of(&record_type, row),
                    name: fqdn(&text(&row["name"]), zone_id),
                    ttl: row["ttl"].as_u64().map_or(DEFAULT_TTL, |ttl| ttl as u32),
                    proxied: None,
                    note: None,
                    record_type,
                }
            })
            .collect())
    }

    async fn create_record(&self, zone_id: &str, record: &RecordInput) -> Result<()> {
        self.save(zone_id, false, item(zone_id, record)).await
    }

    async fn update_record(&self, zone_id: &str, record_id: &str, record: &RecordInput) -> Result<()> {
        let new = item(zone_id, record);
        let new_id = id_of(&new);
        self.save(zone_id, true, new).await?;

        // A changed name or value is a different record to Spaceship, so the old one remains...
        if new_id != record_id {
            self.delete_record(zone_id, record_id).await?;
        }
        Ok(())
    }

    async fn delete_record(&self, zone_id: &str, record_id: &str) -> Result<()> {
        let mut parts = record_id.splitn(3, ':');
        let (Some(label), Some(record_type), Some(value)) = (parts.next(), parts.next(), parts.next()) else {
            return Err(self.api.error("invalid record id"));
        };
        let mut item = json!({ "type": record_type, "name": label });
        fill(&mut item, record_type, value);

        let request = self.api.delete(&format!("/v1/dns/records/{zone_id}"));
        self.send(request.json(&json!([item]))).await?;
        Ok(())
    }
}
