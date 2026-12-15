use async_trait::async_trait;
use reqwest::RequestBuilder;
use serde_json::{Value, json};

use crate::http::{Api, rows, text};
use crate::name::{fqdn, relative, split_priority};
use crate::{Provider, Record, RecordInput, Result, Zone};

const DEFAULT_TTL: u32 = 300;

/// Hostinger stores records as `name` + `type` groups and has no record ids, so an id here
/// is `label:TYPE:value`, and changing one value rewrites its group without losing the rest.
pub(crate) struct Hostinger {
    api: Api,
    token: String,
}

impl Hostinger {
    pub fn new(token: String, endpoint: Option<&str>) -> Result<Self> {
        let api = Api::new("Hostinger", "https://developers.hostinger.com", endpoint)?;
        Ok(Self { api, token })
    }

    async fn send(&self, request: RequestBuilder) -> Result<Value> {
        self.api.send(request.bearer_auth(&self.token)).await
    }

    async fn groups(&self, zone_id: &str) -> Result<Vec<Value>> {
        let body = self.send(self.api.get(&format!("/api/dns/v1/zones/{zone_id}"))).await?;
        Ok(rows(&body).to_vec())
    }

    async fn put(&self, zone_id: &str, overwrite: bool, group: Value) -> Result<()> {
        let request = self.api.put(&format!("/api/dns/v1/zones/{zone_id}"));
        self.send(request.json(&json!({ "overwrite": overwrite, "zone": [group] })))
            .await?;
        Ok(())
    }

    /// The record's group and the position of its value in that group.
    async fn locate(&self, zone_id: &str, record_id: &str) -> Result<(Value, usize)> {
        let mut parts = record_id.splitn(3, ':');
        let (Some(label), Some(record_type), Some(value)) = (parts.next(), parts.next(), parts.next()) else {
            return Err(self.api.error("invalid record id"));
        };

        self.groups(zone_id)
            .await?
            .into_iter()
            .find(|group| group["name"] == label && group["type"] == record_type)
            .and_then(|group| {
                let index = rows(&group["records"]).iter().position(|row| row["content"] == value)?;
                Some((group, index))
            })
            .ok_or_else(|| {
                self.api
                    .error("the record no longer exists; sync the zone and try again")
            })
    }

    async fn remove(&self, zone_id: &str, mut group: Value, index: usize) -> Result<()> {
        if let Some(values) = group["records"].as_array_mut() {
            values.remove(index);
            if !values.is_empty() {
                return self.put(zone_id, true, group).await;
            }
        }

        let request = self.api.delete(&format!("/api/dns/v1/zones/{zone_id}"));
        let filters = json!({ "filters": [{ "name": group["name"], "type": group["type"] }] });
        self.send(request.json(&filters)).await?;
        Ok(())
    }
}

fn group(zone_id: &str, record: &RecordInput) -> Value {
    let label = match relative(&record.name, zone_id) {
        "" => "@",
        label => label,
    };
    let mut value = json!({ "content": record.content.trim() });
    if record.record_type == "MX" {
        let (priority, host) = split_priority(&record.content);
        value = json!({ "content": host, "priority": priority.unwrap_or(10) });
    }

    json!({
        "name": label,
        "type": record.record_type,
        "ttl": record.ttl.unwrap_or(DEFAULT_TTL),
        "records": [value],
    })
}

#[async_trait]
impl Provider for Hostinger {
    async fn test_connection(&self) -> Result<()> {
        let request = self.api.get("/api/domains/v1/portfolio").query(&[("page", 1)]);
        self.send(request).await?;
        Ok(())
    }

    async fn list_zones(&self) -> Result<Vec<Zone>> {
        let mut zones = Vec::new();
        for page in 1.. {
            let request = self.api.get("/api/domains/v1/portfolio");
            let body = self.send(request.query(&[("page", page), ("per_page", 100)])).await?;
            let batch = rows(&body);
            zones.extend(
                batch
                    .iter()
                    .map(|row| text(&row["domain"]))
                    .filter(|domain| !domain.is_empty())
                    .map(|domain| Zone {
                        id: domain.clone(),
                        name: domain,
                    }),
            );
            if batch.len() < 100 {
                break;
            }
        }
        Ok(zones)
    }

    async fn list_records(&self, zone_id: &str) -> Result<Vec<Record>> {
        let mut records = Vec::new();
        for group in self.groups(zone_id).await? {
            let label = text(&group["name"]);
            let record_type = text(&group["type"]);
            for row in rows(&group["records"]) {
                let value = text(&row["content"]);
                let content = match row["priority"].as_u64() {
                    Some(priority) if record_type == "MX" => format!("{priority} {value}"),
                    _ => value.clone(),
                };
                records.push(Record {
                    id: format!("{label}:{record_type}:{value}"),
                    record_type: record_type.clone(),
                    name: fqdn(&label, zone_id),
                    ttl: group["ttl"].as_u64().map_or(DEFAULT_TTL, |ttl| ttl as u32),
                    proxied: None,
                    note: None,
                    content,
                });
            }
        }
        Ok(records)
    }

    async fn create_record(&self, zone_id: &str, record: &RecordInput) -> Result<()> {
        self.put(zone_id, false, group(zone_id, record)).await
    }

    async fn update_record(&self, zone_id: &str, record_id: &str, record: &RecordInput) -> Result<()> {
        let (mut old, index) = self.locate(zone_id, record_id).await?;
        let new = group(zone_id, record);

        if old["name"] == new["name"] && old["type"] == new["type"] {
            old["ttl"] = new["ttl"].clone();
            old["records"][index] = new["records"][0].clone();
            return self.put(zone_id, true, old).await;
        }

        // Written before the old value is removed, so a failure never loses the record...
        self.put(zone_id, false, new).await?;
        self.remove(zone_id, old, index).await
    }

    async fn delete_record(&self, zone_id: &str, record_id: &str) -> Result<()> {
        let (group, index) = self.locate(zone_id, record_id).await?;
        self.remove(zone_id, group, index).await
    }
}
