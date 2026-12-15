use async_trait::async_trait;
use reqwest::RequestBuilder;
use serde_json::{Value, json};

use crate::http::{Api, reason, rows, text};
use crate::name::split_priority;
use crate::{Provider, Record, RecordInput, Result, Zone};

pub(crate) struct Cloudflare {
    api: Api,
    token: String,
}

impl Cloudflare {
    pub fn new(token: String, endpoint: Option<&str>) -> Result<Self> {
        let api = Api::new("Cloudflare", "https://api.cloudflare.com/client/v4", endpoint)?;
        Ok(Self { api, token })
    }

    async fn send(&self, request: RequestBuilder) -> Result<Value> {
        let mut body = self.api.send(request.bearer_auth(&self.token)).await?;
        if body["success"] == false {
            return Err(self
                .api
                .error(reason(&body).unwrap_or_else(|| "request refused".into())));
        }
        Ok(body["result"].take())
    }

    async fn paged(&self, path: &str, per_page: usize) -> Result<Vec<Value>> {
        let mut all = Vec::new();
        for page in 1.. {
            let request = self.api.get(path).query(&[("per_page", per_page), ("page", page)]);
            let result = self.send(request).await?;
            let batch = rows(&result);
            all.extend_from_slice(batch);
            if batch.len() < per_page {
                break;
            }
        }
        Ok(all)
    }

    fn payload(&self, record: &RecordInput) -> Result<Value> {
        let content = record.content.trim();
        let mut body = json!({
            "type": record.record_type,
            "name": record.name,
            "ttl": record.ttl.unwrap_or(1),
        });

        match record.record_type.as_str() {
            "MX" => {
                let (priority, host) = split_priority(content);
                body["content"] = json!(host);
                body["priority"] = json!(priority.unwrap_or(10));
            }
            "SRV" => {
                let parts: Vec<&str> = content.split_whitespace().collect();
                let numbers: Vec<u16> = parts.iter().take(3).filter_map(|part| part.parse().ok()).collect();
                if parts.len() != 4 || numbers.len() != 3 {
                    return Err(self.api.error("an SRV value must be \"priority weight port target\""));
                }
                body["data"] = json!({
                    "priority": numbers[0], "weight": numbers[1], "port": numbers[2], "target": parts[3],
                });
            }
            "CAA" => {
                let next = |text: &'_ str| {
                    text.split_once(char::is_whitespace)
                        .map(|(head, rest)| (head.to_string(), rest.trim_start().to_string()))
                };
                let parts = next(content).and_then(|(flags, rest)| {
                    let (tag, value) = next(&rest)?;
                    Some((flags.parse::<u8>().ok()?, tag, value))
                });
                let Some((flags, tag, value)) = parts else {
                    return Err(self.api.error("a CAA value must be `flags tag \"value\"`"));
                };
                body["data"] = json!({ "flags": flags, "tag": tag, "value": value.trim().trim_matches('"') });
            }
            _ => body["content"] = json!(content),
        }

        if matches!(record.record_type.as_str(), "A" | "AAAA" | "CNAME") {
            body["proxied"] = json!(record.proxied);
        }
        Ok(body)
    }
}

#[async_trait]
impl Provider for Cloudflare {
    async fn test_connection(&self) -> Result<()> {
        self.send(self.api.get("/zones").query(&[("per_page", 1)])).await?;
        Ok(())
    }

    async fn list_zones(&self) -> Result<Vec<Zone>> {
        let zones = self.paged("/zones", 50).await?;
        Ok(zones
            .iter()
            .map(|zone| Zone {
                id: text(&zone["id"]),
                name: text(&zone["name"]),
            })
            .collect())
    }

    async fn list_records(&self, zone_id: &str) -> Result<Vec<Record>> {
        let records = self.paged(&format!("/zones/{zone_id}/dns_records"), 100).await?;
        Ok(records
            .iter()
            .map(|row| {
                let record_type = text(&row["type"]);
                let mut content = text(&row["content"]);
                // SRV and MX priorities arrive beside the value...
                if let ("MX" | "SRV", Some(priority)) = (record_type.as_str(), row["priority"].as_u64()) {
                    let value = content.split_whitespace().collect::<Vec<_>>().join(" ");
                    content = format!("{priority} {value}");
                }
                Record {
                    id: text(&row["id"]),
                    name: text(&row["name"]),
                    ttl: row["ttl"].as_u64().unwrap_or(1) as u32,
                    proxied: row["proxied"].as_bool(),
                    note: None,
                    record_type,
                    content,
                }
            })
            .collect())
    }

    async fn create_record(&self, zone_id: &str, record: &RecordInput) -> Result<()> {
        let request = self.api.post(&format!("/zones/{zone_id}/dns_records"));
        self.send(request.json(&self.payload(record)?)).await?;
        Ok(())
    }

    async fn update_record(&self, zone_id: &str, record_id: &str, record: &RecordInput) -> Result<()> {
        let request = self.api.put(&format!("/zones/{zone_id}/dns_records/{record_id}"));
        self.send(request.json(&self.payload(record)?)).await?;
        Ok(())
    }

    async fn delete_record(&self, zone_id: &str, record_id: &str) -> Result<()> {
        let request = self.api.delete(&format!("/zones/{zone_id}/dns_records/{record_id}"));
        self.send(request).await?;
        Ok(())
    }
}
