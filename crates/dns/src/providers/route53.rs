use async_trait::async_trait;
use aws_sdk_route53::Client;
use aws_sdk_route53::config::{BehaviorVersion, Credentials, Region};
use aws_sdk_route53::error::{DisplayErrorContext, ProvideErrorMetadata, SdkError};
use aws_sdk_route53::types::{Change, ChangeAction, ChangeBatch, ResourceRecord, ResourceRecordSet, RrType};
use aws_smithy_http_client::tls::{self, rustls_provider::CryptoMode};

use crate::name::{quote_txt, trim_dot};
use crate::{Error, Provider, Record, RecordInput, Result, Zone};

/// Route 53 manages record sets, so an id here is `TYPE:name` and a set's values are one per line.
pub(crate) struct Route53 {
    client: Client,
}

impl Route53 {
    pub fn new(access_key: String, secret_key: String, endpoint: Option<&str>) -> Self {
        let http = aws_smithy_http_client::Builder::new()
            .tls_provider(tls::Provider::Rustls(CryptoMode::Ring))
            .build_https();
        let mut config = aws_sdk_route53::Config::builder()
            .behavior_version(BehaviorVersion::latest())
            .region(Region::new("us-east-1"))
            .credentials_provider(Credentials::new(access_key, secret_key, None, None, "stored"))
            .http_client(http);
        if let Some(endpoint) = endpoint {
            config = config.endpoint_url(endpoint);
        }
        Self {
            client: Client::from_conf(config.build()),
        }
    }

    async fn find(&self, zone_id: &str, record_type: &str, name: &str) -> Result<Option<ResourceRecordSet>> {
        let found = self
            .client
            .list_resource_record_sets()
            .hosted_zone_id(zone_id)
            .start_record_name(format!("{name}."))
            .start_record_type(RrType::from(record_type))
            .max_items(1)
            .send()
            .await
            .map_err(failure)?;

        Ok(found
            .resource_record_sets
            .into_iter()
            .next()
            .filter(|set| set.r#type.as_str() == record_type && decode_name(&set.name) == name))
    }

    async fn apply(&self, zone_id: &str, changes: Vec<Change>) -> Result<()> {
        let batch = ChangeBatch::builder()
            .set_changes(Some(changes))
            .build()
            .map_err(invalid)?;
        self.client
            .change_resource_record_sets()
            .hosted_zone_id(zone_id)
            .change_batch(batch)
            .send()
            .await
            .map_err(failure)?;
        Ok(())
    }

    async fn existing(&self, zone_id: &str, record_id: &str) -> Result<ResourceRecordSet> {
        let (record_type, name) = parse_id(record_id)?;
        self.find(zone_id, record_type, name)
            .await?
            .ok_or_else(|| Error::new("Route 53: the record no longer exists; sync the zone and try again"))
    }
}

fn failure<E, R>(error: SdkError<E, R>) -> Error
where
    E: ProvideErrorMetadata + std::error::Error + Send + Sync + 'static,
    R: std::fmt::Debug + Send + Sync + 'static,
{
    match error.as_service_error().and_then(ProvideErrorMetadata::message) {
        Some(message) => Error::new(format!("Route 53: {message}")),
        None => Error::new(format!("Route 53: {}", DisplayErrorContext(&error))),
    }
}

fn invalid(error: impl std::fmt::Display) -> Error {
    Error::new(format!("Route 53: {error}"))
}

fn parse_id(record_id: &str) -> Result<(&str, &str)> {
    record_id
        .split_once(':')
        .ok_or_else(|| Error::new("Route 53: invalid record id"))
}

/// Route 53 escapes characters such as `*` as `\052`.
fn decode_name(name: &str) -> String {
    trim_dot(name).replace("\\052", "*").replace("\\100", "@")
}

/// Alias and routing-policy sets cannot be edited as plain values, so they carry a note.
fn listed(set: &ResourceRecordSet) -> Record {
    let name = decode_name(&set.name);
    let record_type = set.r#type.as_str().to_string();
    // Routing-policy sets share a type and name, and only their identifier tells them apart...
    let id = match set.set_identifier() {
        Some(identifier) => format!("{record_type}:{name}:{identifier}"),
        None => format!("{record_type}:{name}"),
    };
    let (content, ttl) = match set.alias_target() {
        Some(alias) => (trim_dot(alias.dns_name()).to_string(), 0),
        None => {
            let values: Vec<&str> = set.resource_records().iter().map(|r| r.value.as_str()).collect();
            (values.join("\n"), set.ttl.unwrap_or(300) as u32)
        }
    };

    Record {
        id,
        record_type,
        name,
        content,
        ttl,
        proxied: None,
        note: note(set),
    }
}

fn note(set: &ResourceRecordSet) -> Option<String> {
    let policy = if let Some(weight) = set.weight {
        Some(format!("Weighted {weight}"))
    } else if let Some(region) = set.region() {
        Some(format!("Latency {}", region.as_str()))
    } else if let Some(failover) = set.failover() {
        Some(format!("Failover {}", failover.as_str().to_ascii_lowercase()))
    } else if set.geo_location().is_some() {
        Some("Geolocation".to_string())
    } else if set.geo_proximity_location().is_some() {
        Some("Geoproximity".to_string())
    } else if set.cidr_routing_config().is_some() {
        Some("IP-based".to_string())
    } else if set.multi_value_answer == Some(true) {
        Some("Multivalue".to_string())
    } else {
        None
    };
    let parts: Vec<String> = [
        set.alias_target().map(|_| "Alias".to_string()),
        policy,
        set.set_identifier().map(str::to_string),
        set.traffic_policy_instance_id().map(|_| "Traffic policy".to_string()),
    ]
    .into_iter()
    .flatten()
    .collect();

    (!parts.is_empty()).then(|| parts.join(" · "))
}

fn change(action: ChangeAction, set: ResourceRecordSet) -> Result<Change> {
    Change::builder()
        .action(action)
        .resource_record_set(set)
        .build()
        .map_err(invalid)
}

fn record_set(record: &RecordInput) -> Result<ResourceRecordSet> {
    let values = record
        .content
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            ResourceRecord::builder()
                .value(quote_txt(&record.record_type, line))
                .build()
                .map_err(invalid)
        })
        .collect::<Result<Vec<_>>>()?;

    ResourceRecordSet::builder()
        .name(format!("{}.", trim_dot(&record.name)))
        .r#type(RrType::from(record.record_type.as_str()))
        .ttl(record.ttl.filter(|ttl| *ttl > 0).unwrap_or(300).into())
        .set_resource_records(Some(values))
        .build()
        .map_err(invalid)
}

#[async_trait]
impl Provider for Route53 {
    async fn test_connection(&self) -> Result<()> {
        self.client
            .list_hosted_zones()
            .max_items(1)
            .send()
            .await
            .map_err(failure)?;
        Ok(())
    }

    async fn list_zones(&self) -> Result<Vec<Zone>> {
        let mut zones = Vec::new();
        let mut marker = None;
        loop {
            let page = self
                .client
                .list_hosted_zones()
                .set_marker(marker)
                .send()
                .await
                .map_err(failure)?;
            zones.extend(page.hosted_zones.iter().map(|zone| Zone {
                id: zone.id.trim_start_matches("/hostedzone/").to_string(),
                name: trim_dot(&zone.name).to_string(),
            }));
            if !page.is_truncated {
                return Ok(zones);
            }
            marker = page.next_marker;
        }
    }

    async fn list_records(&self, zone_id: &str) -> Result<Vec<Record>> {
        let mut records = Vec::new();
        let (mut name, mut record_type, mut identifier) = (None, None, None);
        loop {
            let page = self
                .client
                .list_resource_record_sets()
                .hosted_zone_id(zone_id)
                .set_start_record_name(name)
                .set_start_record_type(record_type)
                .set_start_record_identifier(identifier)
                .send()
                .await
                .map_err(failure)?;

            records.extend(page.resource_record_sets.iter().map(listed));

            if !page.is_truncated {
                return Ok(records);
            }
            name = page.next_record_name;
            record_type = page.next_record_type;
            identifier = page.next_record_identifier;
        }
    }

    async fn create_record(&self, zone_id: &str, record: &RecordInput) -> Result<()> {
        self.apply(zone_id, vec![change(ChangeAction::Create, record_set(record)?)?])
            .await
    }

    async fn update_record(&self, zone_id: &str, record_id: &str, record: &RecordInput) -> Result<()> {
        let (old_type, old_name) = parse_id(record_id)?;
        let mut changes = Vec::new();
        let mut action = ChangeAction::Upsert;

        // A rename is one atomic batch, and creating refuses to overwrite another set...
        if old_type != record.record_type || old_name != trim_dot(&record.name) {
            changes.push(change(ChangeAction::Delete, self.existing(zone_id, record_id).await?)?);
            action = ChangeAction::Create;
        }
        changes.push(change(action, record_set(record)?)?);
        self.apply(zone_id, changes).await
    }

    async fn delete_record(&self, zone_id: &str, record_id: &str) -> Result<()> {
        let existing = self.existing(zone_id, record_id).await?;
        self.apply(zone_id, vec![change(ChangeAction::Delete, existing)?]).await
    }
}
