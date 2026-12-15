use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use futures_util::{StreamExt, TryStreamExt, stream};
use reqwest::Method;
use serde_json::{Value, json};
use sha1::{Digest, Sha1};

use crate::http::{Api, rows, text};
use crate::name::{fqdn, quote_txt, relative, unquote_txt};
use crate::{Provider, Record, RecordInput, Result, Zone};

pub(crate) struct Ovh {
    api: Api,
    application_key: String,
    application_secret: String,
    consumer_key: String,
}

impl Ovh {
    pub fn new(
        region: &str,
        application_key: String,
        application_secret: String,
        consumer_key: String,
        endpoint: Option<&str>,
    ) -> Result<Self> {
        // Only known hosts, so signed requests never go to a user-typed address...
        let base = match region {
            "ovh-ca" => "https://ca.api.ovh.com/1.0",
            "ovh-us" => "https://api.us.ovhcloud.com/1.0",
            "kimsufi-eu" => "https://eu.api.kimsufi.com/1.0",
            "kimsufi-ca" => "https://ca.api.kimsufi.com/1.0",
            "soyoustart-eu" => "https://eu.api.soyoustart.com/1.0",
            "soyoustart-ca" => "https://ca.api.soyoustart.com/1.0",
            _ => "https://eu.api.ovh.com/1.0",
        };
        Ok(Self {
            api: Api::new("OVHcloud", base, endpoint)?,
            application_key,
            application_secret,
            consumer_key,
        })
    }

    async fn call(&self, method: Method, path: &str, body: Option<Value>) -> Result<Value> {
        let body = body.map(|body| body.to_string()).unwrap_or_default();
        let timestamp = self.timestamp().await;
        let signed = format!(
            "{}+{}+{method}+{}{path}+{body}+{timestamp}",
            self.application_secret, self.consumer_key, self.api.base,
        );
        let signature: String = Sha1::digest(signed.as_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();

        let mut request = self
            .api
            .request(method, path)
            .header("X-Ovh-Application", &self.application_key)
            .header("X-Ovh-Consumer", &self.consumer_key)
            .header("X-Ovh-Timestamp", timestamp)
            .header("X-Ovh-Signature", format!("$1${signature}"));
        if !body.is_empty() {
            request = request.header("Content-Type", "application/json").body(body);
        }
        self.api.send(request).await
    }

    /// OVH rejects signatures made with a drifted clock, so its own time is preferred.
    async fn timestamp(&self) -> u64 {
        match self
            .api
            .send(self.api.get("/auth/time"))
            .await
            .map(|time| time.as_u64())
        {
            Ok(Some(time)) => time,
            _ => SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_secs()),
        }
    }

    /// Changes only go live once the zone is refreshed.
    async fn refresh(&self, zone_id: &str) -> Result<()> {
        self.call(Method::POST, &format!("/domain/zone/{zone_id}/refresh"), None)
            .await?;
        Ok(())
    }
}

fn payload(zone_id: &str, record: &RecordInput) -> Value {
    let mut body = json!({
        "subDomain": relative(&record.name, zone_id),
        "target": quote_txt(&record.record_type, &record.content),
    });
    if let Some(ttl) = record.ttl.filter(|ttl| *ttl > 0) {
        body["ttl"] = json!(ttl);
    }
    body
}

#[async_trait]
impl Provider for Ovh {
    async fn test_connection(&self) -> Result<()> {
        self.call(Method::GET, "/domain/zone", None).await?;
        Ok(())
    }

    async fn list_zones(&self) -> Result<Vec<Zone>> {
        let zones = self.call(Method::GET, "/domain/zone", None).await?;
        Ok(rows(&zones)
            .iter()
            .map(|name| Zone {
                id: text(name),
                name: text(name),
            })
            .collect())
    }

    async fn list_records(&self, zone_id: &str) -> Result<Vec<Record>> {
        let path = format!("/domain/zone/{zone_id}/record");
        let ids = self.call(Method::GET, &path, None).await?;
        let paths: Vec<String> = rows(&ids).iter().map(|id| format!("{path}/{}", text(id))).collect();
        let records: Vec<Value> = stream::iter(paths)
            .map(|path| async move { self.call(Method::GET, &path, None).await })
            .buffered(8)
            .try_collect()
            .await?;

        Ok(records
            .iter()
            .map(|row| Record {
                id: text(&row["id"]),
                record_type: text(&row["fieldType"]),
                name: fqdn(&text(&row["subDomain"]), zone_id),
                content: unquote_txt(&text(&row["target"])),
                ttl: row["ttl"].as_u64().filter(|ttl| *ttl > 0).unwrap_or(3600) as u32,
                proxied: None,
                note: None,
            })
            .collect())
    }

    async fn create_record(&self, zone_id: &str, record: &RecordInput) -> Result<()> {
        let mut body = payload(zone_id, record);
        body["fieldType"] = json!(record.record_type);
        self.call(Method::POST, &format!("/domain/zone/{zone_id}/record"), Some(body))
            .await?;
        self.refresh(zone_id).await
    }

    async fn update_record(&self, zone_id: &str, record_id: &str, record: &RecordInput) -> Result<()> {
        let path = format!("/domain/zone/{zone_id}/record/{record_id}");
        let old = self.call(Method::GET, &path, None).await?;

        // A record's type is fixed once created...
        if old["fieldType"] != record.record_type.as_str() {
            self.create_record(zone_id, record).await?;
            return self.delete_record(zone_id, record_id).await;
        }

        self.call(Method::PUT, &path, Some(payload(zone_id, record))).await?;
        self.refresh(zone_id).await
    }

    async fn delete_record(&self, zone_id: &str, record_id: &str) -> Result<()> {
        let path = format!("/domain/zone/{zone_id}/record/{record_id}");
        self.call(Method::DELETE, &path, None).await?;
        self.refresh(zone_id).await
    }
}
