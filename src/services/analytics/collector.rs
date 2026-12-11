//! Tails each server's access log from a stored position and adds new requests to the buckets.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::time::Duration;

use builder::utils::builder::shared::traefik::to_punycode;
use laravel::cache;
use laravel::db::{self, col, values};
use laravel::model::{create, update};
use laravel::prelude::*;
use os::OsCli;
use os::docker::core::Mount;
use os::exec::ExecError;
use sha2::{Digest, Sha256};

use crate::config::analytics::Analytics;
use crate::models::{AccessLogCursor, Server, Service, ServiceDomain};
use crate::services::agent::types::{TRAEFIK_ACCESS_LOG, TRAEFIK_IMAGE};
use crate::services::analytics::access_log::{self, Entry};
use crate::services::analytics::geo::Geo;
use crate::services::server_executor::{Route, ServerExecutor};

/// Below the 256 KiB an agent mailbox keeps of a command's output.
pub const CHUNK_BYTES: u64 = 192 * 1024;
const CHUNKS_PER_SYNC: usize = 40;
const TIMEOUT: Duration = Duration::from_secs(60);
/// A sync that outlives this is cut short; the stored position lets the next minute resume.
pub const SYNC_BUDGET: Duration = Duration::from_secs(45);
/// How far back a visitor still counts as live.
const LIVE_SECONDS: i64 = 300;
/// Written by server setup, as opposed to the panel's own proxy.
const SETUP_ACCESS_LOG: &str = "/etc/openoxide/traefik/logs/access.log";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Position {
    pub offset: u64,
    pub anchor_length: u64,
    pub anchor_hash: String,
}

impl Position {
    /// Where the next read starts: early enough to re-check what precedes the offset.
    pub fn read_from(&self) -> u64 {
        self.offset - self.anchor_length.max(self.offset.min(1))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    /// The file no longer holds what was read before: start over.
    Rotated,
    Read {
        lines: Vec<String>,
        next: Position,
        more: bool,
    },
}

fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Splits a chunk read at `position.read_from()` into new complete lines.
pub fn advance(position: &Position, chunk: &[u8]) -> Step {
    let seen = usize::try_from(position.offset - position.read_from()).unwrap_or(usize::MAX);
    let anchored = position.anchor_length > 0;
    if chunk.len() < seen || (anchored && hash(&chunk[..seen]) != position.anchor_hash) {
        return Step::Rotated;
    }

    let fresh = &chunk[seen..];
    let full = chunk.len() as u64 >= CHUNK_BYTES;
    let Some(end) = fresh.iter().rposition(|&byte| byte == b'\n') else {
        // A line longer than a whole chunk would stall the cursor, so it is skipped.
        let next = if full {
            Position {
                offset: position.offset + fresh.len() as u64,
                ..Position::default()
            }
        } else {
            position.clone()
        };
        return Step::Read {
            lines: Vec::new(),
            next,
            more: full,
        };
    };

    let consumed = &fresh[..=end];
    let last_start = consumed[..end]
        .iter()
        .rposition(|&byte| byte == b'\n')
        .map_or(0, |newline| newline + 1);
    let anchor = &consumed[last_start..];
    Step::Read {
        lines: String::from_utf8_lossy(consumed).lines().map(str::to_string).collect(),
        next: Position {
            offset: position.offset + consumed.len() as u64,
            anchor_length: anchor.len() as u64,
            anchor_hash: hash(anchor),
        },
        more: full,
    }
}

struct Target {
    service_id: u64,
    host: String,
    path: String,
}

/// Which of a server's services a request belongs to.
struct Directory {
    services: Vec<u64>,
    /// Services with analytics enabled, each with the Unix second it counts from.
    collecting: HashMap<u64, i64>,
    targets: Vec<Target>,
}

impl Directory {
    async fn load(server_id: u64) -> laravel::Result<Self> {
        let services = Service::query().filter(Service::server_id.eq(server_id)).get().await?;
        let ids: Vec<u64> = services.iter().map(|service| service.id).collect();
        let domains = ServiceDomain::query()
            .filter(ServiceDomain::service_id.is_in(ids.clone()))
            .order_by(ServiceDomain::id.asc())
            .get()
            .await?;

        let collecting = services
            .iter()
            .filter(|service| service.analytics_enabled)
            .map(|service| {
                let since = service.analytics_enabled_at.map_or(i64::MIN, |at| at.as_second());
                (service.id, since)
            })
            .collect();

        let routed = domains
            .into_iter()
            .map(|domain| (domain.service_id, domain.host, domain.path));
        let primary = services
            .into_iter()
            .filter_map(|service| Some((service.id, service.domain?, String::new())));
        let targets = routed
            .chain(primary)
            .map(|(service_id, host, path)| Target {
                service_id,
                host: to_punycode(&host).to_ascii_lowercase(),
                path: path.trim().trim_end_matches('/').to_string(),
            })
            .collect();

        Ok(Self {
            services: ids,
            collecting,
            targets,
        })
    }

    fn collects(&self, service_id: u64, at: i64) -> bool {
        self.collecting.get(&service_id).is_some_and(|&since| at >= since)
    }

    /// The router name the panel writes (`openoxide-svc-<id>-…`) wins over the host.
    fn service_for(&self, entry: &Entry) -> Option<u64> {
        let named = entry.router.strip_prefix("openoxide-svc-").and_then(|rest| {
            let digits = rest.split(['-', '@']).next()?;
            digits.parse::<u64>().ok()
        });
        if let Some(id) = named.filter(|id| self.services.contains(id)) {
            return Some(id);
        }

        self.targets
            .iter()
            .filter(|target| target.host == entry.host)
            .filter(|target| {
                entry
                    .path
                    .strip_prefix(&target.path)
                    .is_some_and(|rest| target.path.is_empty() || rest.is_empty() || rest.starts_with('/'))
            })
            // The longest prefix wins; on a tie, the first listed.
            .rev()
            .max_by_key(|target| target.path.len())
            .map(|target| target.service_id)
    }
}

/// The first minute that is still live.
pub fn live_since() -> i64 {
    let now = laravel::now().timestamp().as_second();
    now - now.rem_euclid(60) - LIVE_SECONDS
}

#[derive(Default)]
struct Totals {
    requests: i64,
    classes: [i64; 4],
    bytes_sent: i64,
    duration_ms: i64,
}

#[derive(Default)]
struct Batch {
    buckets: BTreeMap<(u64, i64), Totals>,
    breakdowns: HashMap<(u64, i64, &'static str, String), (i64, i64)>,
    requests: u64,
}

impl Batch {
    fn add(&mut self, service_id: u64, entry: Entry, geo: &Geo) {
        let totals = self
            .buckets
            .entry((service_id, entry.at - entry.at.rem_euclid(60)))
            .or_default();
        totals.requests += 1;
        // 1xx (a protocol upgrade) counts as success.
        let class = match entry.status {
            ..300 => 0,
            300..400 => 1,
            400..500 => 2,
            _ => 3,
        };
        totals.classes[class] += 1;
        totals.bytes_sent += entry.bytes_sent;
        totals.duration_ms += entry.duration_ms;

        // Kept per minute and only while live, so visitor hashes do not pile up.
        if let Some(ip) = entry.client_ips.first()
            && entry.at >= live_since()
        {
            let visitor = hash(format!("{service_id}:{ip}").as_bytes());
            let minute = entry.at - entry.at.rem_euclid(60);
            self.breakdowns
                .entry((service_id, minute, "visitor", visitor))
                .or_default()
                .0 += 1;
        }

        let location = geo.locate(entry.country_header.as_deref(), &entry.client_ips);
        let window = entry.at - entry.at.rem_euclid(300);
        let dimensions = [
            Some(("country", location.country)),
            location.region.map(|region| ("region", region)),
            Some(("path", entry.path)),
        ];
        for (dimension, value) in dimensions.into_iter().flatten() {
            let (requests, bytes) = self
                .breakdowns
                .entry((service_id, window, dimension, value))
                .or_default();
            *requests += 1;
            *bytes += entry.bytes_sent;
        }
        self.requests += 1;
    }

    async fn save(self) -> laravel::Result<()> {
        db::table("service_traffic_breakdowns")
            .filter(col("dimension").eq("visitor") & col("bucket").lt(live_since()))
            .delete()
            .await?;
        for ((service_id, bucket), totals) in self.buckets {
            db::table("service_traffic_buckets")
                .upsert(
                    values! {
                        service_id: service_id,
                        bucket: bucket,
                        requests: totals.requests,
                        status_2xx: totals.classes[0],
                        status_3xx: totals.classes[1],
                        status_4xx: totals.classes[2],
                        status_5xx: totals.classes[3],
                        bytes_sent: totals.bytes_sent,
                        total_duration_ms: totals.duration_ms,
                    },
                    ["service_id", "bucket"],
                    values! {
                        requests: col("service_traffic_buckets.requests") + db::excluded("requests"),
                        status_2xx: col("service_traffic_buckets.status_2xx") + db::excluded("status_2xx"),
                        status_3xx: col("service_traffic_buckets.status_3xx") + db::excluded("status_3xx"),
                        status_4xx: col("service_traffic_buckets.status_4xx") + db::excluded("status_4xx"),
                        status_5xx: col("service_traffic_buckets.status_5xx") + db::excluded("status_5xx"),
                        bytes_sent: col("service_traffic_buckets.bytes_sent") + db::excluded("bytes_sent"),
                        total_duration_ms: col("service_traffic_buckets.total_duration_ms")
                            + db::excluded("total_duration_ms"),
                    },
                )
                .await?;
        }
        for ((service_id, bucket, dimension, value), (requests, bytes_sent)) in self.breakdowns {
            db::table("service_traffic_breakdowns")
                .upsert(
                    values! {
                        service_id: service_id,
                        bucket: bucket,
                        dimension: dimension,
                        value: value,
                        requests: requests,
                        bytes_sent: bytes_sent,
                    },
                    ["service_id", "dimension", "bucket", "value"],
                    values! {
                        requests: col("service_traffic_breakdowns.requests") + db::excluded("requests"),
                        bytes_sent: col("service_traffic_breakdowns.bytes_sent") + db::excluded("bytes_sent"),
                    },
                )
                .await?;
        }
        Ok(())
    }
}

#[derive(Debug)]
pub struct Ingested {
    pub requests: u64,
    /// More of the file is waiting.
    pub more: bool,
}

/// Where ingestion of one log stands.
pub async fn position(server_id: u64, path: &str) -> laravel::Result<Position> {
    let cursor = AccessLogCursor::query()
        .filter(AccessLogCursor::server_id.eq(server_id) & AccessLogCursor::path.eq(path))
        .first()
        .await?;
    Ok(cursor.map_or_else(Position::default, |cursor| Position {
        offset: u64::try_from(cursor.position).unwrap_or(0),
        anchor_length: u64::try_from(cursor.anchor_length).unwrap_or(0),
        anchor_hash: cursor.anchor_hash,
    }))
}

async fn store_position(server_id: u64, path: &str, next: &Position) -> laravel::Result<()> {
    let offset = i64::try_from(next.offset).unwrap_or(i64::MAX);
    let anchor_length = i64::try_from(next.anchor_length).unwrap_or(0);
    let existing = AccessLogCursor::query()
        .filter(AccessLogCursor::server_id.eq(server_id) & AccessLogCursor::path.eq(path))
        .first()
        .await?;
    match existing {
        Some(mut cursor) => {
            update!(cursor {
                position: offset,
                anchor_length: anchor_length,
                anchor_hash: next.anchor_hash.clone(),
            })
            .await?;
        }
        None => {
            create!(AccessLogCursor {
                server_id: server_id,
                path: path,
                position: offset,
                anchor_length: anchor_length,
                anchor_hash: next.anchor_hash.clone(),
            })
            .await?;
        }
    }
    Ok(())
}

/// Ingests a chunk read from `position(..).read_from()`. Counts and cursor commit together, so a
/// line is never counted twice.
pub async fn ingest(server_id: u64, path: &str, chunk: &[u8]) -> laravel::Result<Ingested> {
    let current = position(server_id, path).await?;
    let (lines, next, more) = match advance(&current, chunk) {
        Step::Rotated => {
            store_position(server_id, path, &Position::default()).await?;
            return Ok(Ingested {
                requests: 0,
                more: true,
            });
        }
        Step::Read { lines, next, more } => (lines, next, more),
    };
    if next == current {
        return Ok(Ingested { requests: 0, more });
    }

    let directory = Directory::load(server_id).await?;
    let geo = Geo::open(laravel::config().section::<Analytics>().geoip_db.as_deref());
    let mut batch = Batch::default();
    for entry in lines.iter().filter_map(|line| access_log::parse(line)) {
        // Routed before filtering, so a disabled service's requests never count for another.
        if let Some(service_id) = directory.service_for(&entry)
            && directory.collects(service_id, entry.at)
        {
            batch.add(service_id, entry, &geo);
        }
    }
    let requests = batch.requests;

    db::transaction(async |_| {
        batch.save().await?;
        store_position(server_id, path, &next).await
    })
    .await?;

    Ok(Ingested { requests, more })
}

async fn read_chunk(executor: &ServerExecutor, path: &str, from: u64) -> Result<Option<String>, String> {
    let builders = executor.builders(TIMEOUT);
    let os = OsCli::new(&builders);
    match os.file(path).exists().run().await {
        Ok(_) => {}
        Err(ExecError::CommandFailed { .. }) => return Ok(None),
        Err(error) => return Err(error.to_string()),
    }

    let read = os.file(path).read().from_byte(from).max_bytes(CHUNK_BYTES);
    let output = match executor.route() {
        Route::Ssh => read.execute().await,
        // The gRPC host does not run `dd`, so it runs in the Traefik image instead.
        Route::Grpc => {
            let (program, args) = read.command();
            let directory = Path::new(path).parent().and_then(Path::to_str).unwrap_or("/");
            executor
                .docker(TIMEOUT)
                .containers()
                .create(TRAEFIK_IMAGE)
                .rm()
                .entrypoint([program])
                .mount(Mount::bind_ro(directory, directory))
                .command(args)
                .run()
                .await
        }
    };
    output
        .map(|output| Some(output.stdout))
        .map_err(|error| error.to_string())
}

/// `None` when there is no log at `path`.
async fn collect_log(executor: &ServerExecutor, server_id: u64, path: &str) -> Result<Option<u64>, String> {
    let mut requests = 0;
    for _ in 0..CHUNKS_PER_SYNC {
        let from = position(server_id, path)
            .await
            .map_err(|error| error.to_string())?
            .read_from();
        let Some(chunk) = read_chunk(executor, path, from).await? else {
            return Ok(None);
        };
        let ingested = ingest(server_id, path, chunk.as_bytes())
            .await
            .map_err(|error| error.to_string())?;
        requests += ingested.requests;
        if !ingested.more {
            break;
        }
    }
    Ok(Some(requests))
}

/// Reads what is new on a server and returns how many requests were added. `None` while another
/// sync of the same server is running.
pub async fn sync(server: &Server) -> Result<Option<u64>, String> {
    let configured = laravel::config().section::<Analytics>().access_log_path.clone();
    let paths = match configured {
        Some(path) if !path.trim().is_empty() => vec![path],
        _ => vec![TRAEFIK_ACCESS_LOG.to_string(), SETUP_ACCESS_LOG.to_string()],
    };
    let executor = ServerExecutor::new(server)?;

    cache::lock(&format!("access-logs:{}", server.id), 5.minutes())
        .map_err(|error| error.to_string())?
        .get(async || {
            let collect = async {
                let mut requests = None;
                for path in &paths {
                    if let Some(added) = collect_log(&executor, server.id, path).await? {
                        *requests.get_or_insert(0) += added;
                    }
                }
                requests.ok_or_else(|| {
                    format!(
                        "No access log at {}. This server's proxy is not writing one: apply the proxy configuration from Infra.",
                        paths.join(" or ")
                    )
                })
            };
            Ok(tokio::time::timeout(SYNC_BUDGET, collect)
                .await
                .unwrap_or_else(|_| Err(format!("access log sync exceeded {}s", SYNC_BUDGET.as_secs()))))
        })
        .await
        .map_err(|error| error.to_string())?
        .transpose()
}
