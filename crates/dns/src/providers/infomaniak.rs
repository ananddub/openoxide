use async_trait::async_trait;
use reqwest::RequestBuilder;
use serde_json::{Value, json};

use crate::http::{Api, reason, rows, text};
use crate::name::{fqdn, quote_txt, relative, unquote_txt};
use crate::{Provider, Record, RecordInput, Result, Zone};

pub(crate) struct Infomaniak {
    api: Api,
    token: String,
}

impl Infomaniak {
    pub fn new(token: String, endpoint: Option<&str>) -> Result<Self> {
        let api = Api::new("Infomaniak", "https://api.infomaniak.com", endpoint)?;
        Ok(Self { api, token })
    }

    async fn send(&self, request: RequestBuilder) -> Result<Value> {
        let body = self.api.send(request.bearer_auth(&self.token)).await?;
        if body["result"] == "error" {
            return Err(self
                .api
                .error(reason(&body).unwrap_or_else(|| "request refused".into())));
        }
        Ok(body)
    }

    async fn paged(&self, path: &str, query: (&str, &str)) -> Result<Vec<Value>> {
        let mut all = Vec::new();
        for page in 1.. {
            let request = self
                .api
                .get(path)
                .query(&[query])
                .query(&[("per_page", 100), ("page", page)]);
            let body = self.send(request).await?;
            all.extend_from_slice(rows(&body["data"]));
            if page >= body["pages"].as_u64().unwrap_or(0) {
                break;
            }
        }
        Ok(all)
    }

    async fn record(&self, zone_id: &str, record_id: &str) -> Result<Value> {
        let request = self.api.get(&format!("/2/zones/{zone_id}/records/{record_id}"));
        Ok(self.send(request).await?["data"].take())
    }
}

fn source(zone_id: &str, record: &RecordInput) -> String {
    match relative(&record.name, zone_id) {
        "" => ".".to_string(),
        label => label.to_string(),
    }
}

fn ttl(record: &RecordInput) -> u32 {
    record.ttl.filter(|ttl| *ttl > 0).unwrap_or(300).clamp(60, 86400)
}

#[async_trait]
impl Provider for Infomaniak {
    async fn test_connection(&self) -> Result<()> {
        let request = self.api.get("/1/products");
        self.send(request.query(&[("service_name", "domain"), ("per_page", "1")]))
            .await?;
        Ok(())
    }

    async fn list_zones(&self) -> Result<Vec<Zone>> {
        let domains = self.paged("/1/products", ("service_name", "domain")).await?;
        Ok(domains
            .iter()
            .map(|row| text(&row["customer_name"]))
            .filter(|name| !name.is_empty())
            .map(|name| Zone { id: name.clone(), name })
            .collect())
    }

    async fn list_records(&self, zone_id: &str) -> Result<Vec<Record>> {
        let path = format!("/2/zones/{zone_id}/records");
        let records = self.paged(&path, ("with", "records_description")).await?;
        Ok(records
            .iter()
            .map(|row| Record {
                id: text(&row["id"]),
                record_type: text(&row["type"]),
                name: fqdn(&text(&row["source"]), zone_id),
                content: unquote_txt(&text(&row["target"])),
                ttl: row["ttl"].as_u64().unwrap_or(300) as u32,
                proxied: None,
                note: None,
            })
            .collect())
    }

    async fn create_record(&self, zone_id: &str, record: &RecordInput) -> Result<()> {
        let request = self.api.post(&format!("/2/zones/{zone_id}/records"));
        self.send(request.json(&json!({
            "type": record.record_type,
            "source": source(zone_id, record),
            "target": quote_txt(&record.record_type, &record.content),
            "ttl": ttl(record),
        })))
        .await?;
        Ok(())
    }

    async fn update_record(&self, zone_id: &str, record_id: &str, record: &RecordInput) -> Result<()> {
        let old = self.record(zone_id, record_id).await?;
        let moved = old["type"] != record.record_type.as_str()
            || fqdn(&text(&old["source"]), zone_id) != fqdn(relative(&record.name, zone_id), zone_id);

        // The update call cannot change a record's name or type...
        if moved {
            self.create_record(zone_id, record).await?;
            return self.delete_record(zone_id, record_id).await;
        }

        let request = self.api.put(&format!("/2/zones/{zone_id}/records/{record_id}"));
        self.send(request.json(&json!({
            "target": quote_txt(&record.record_type, &record.content),
            "ttl": ttl(record),
        })))
        .await?;
        Ok(())
    }

    async fn delete_record(&self, zone_id: &str, record_id: &str) -> Result<()> {
        let request = self.api.delete(&format!("/2/zones/{zone_id}/records/{record_id}"));
        self.send(request).await?;
        Ok(())
    }
}
