use laravel::db::{self, col};
use serde::Serialize;

use crate::models::ServiceTrafficBucket;
use crate::services::analytics::collector;

const TOP: u64 = 10;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, serde::Deserialize, laravel::prelude::Enum)]
pub enum Range {
    #[serde(rename = "1h")]
    Hour,
    #[default]
    #[serde(rename = "24h")]
    Day,
    #[serde(rename = "7d")]
    Week,
    #[serde(rename = "30d")]
    Month,
}

impl Range {
    /// Length of the range and of one chart point, in seconds.
    fn window(self) -> (i64, i64) {
        match self {
            Self::Hour => (3_600, 60),
            Self::Day => (86_400, 1_800),
            Self::Week => (7 * 86_400, 6 * 3_600),
            Self::Month => (30 * 86_400, 86_400),
        }
    }
}

#[derive(Debug, Default, Serialize)]
pub struct Point {
    /// Unix seconds.
    pub at: i64,
    pub requests: i64,
    pub status_2xx: i64,
    pub status_3xx: i64,
    pub status_4xx: i64,
    pub status_5xx: i64,
    pub bytes_sent: i64,
}

#[derive(Debug, Default, Serialize)]
pub struct Summary {
    pub requests: i64,
    pub status_2xx: i64,
    pub status_3xx: i64,
    pub status_4xx: i64,
    pub status_5xx: i64,
    pub bytes_sent: i64,
    /// Share of requests answered 4xx or 5xx, from 0 to 1.
    pub error_rate: f64,
    pub avg_latency_ms: f64,
}

#[derive(Debug, Serialize, db::FromRow)]
pub struct Ranked {
    pub value: String,
    pub requests: i64,
    pub bytes_sent: i64,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub range: Range,
    pub step_seconds: i64,
    /// Unique client addresses seen in the last five minutes, whatever the range.
    pub live_visitors: i64,
    pub summary: Summary,
    pub series: Vec<Point>,
    pub countries: Vec<Ranked>,
    pub regions: Vec<Ranked>,
    pub paths: Vec<Ranked>,
}

async fn top(service_id: u64, dimension: &str, since: i64) -> laravel::Result<Vec<Ranked>> {
    db::table("service_traffic_breakdowns")
        .select((
            "value",
            col("requests").sum().alias("requests"),
            col("bytes_sent").sum().alias("bytes_sent"),
        ))
        .filter(col("service_id").eq(service_id) & col("dimension").eq(dimension) & col("bucket").ge(since))
        .group_by(["value"])
        .order_by(col("requests").sum().desc())
        .order_by("value")
        .limit(TOP)
        .get::<Ranked>()
        .await
}

async fn live_visitors(service_id: u64) -> laravel::Result<i64> {
    let visitors = db::table("service_traffic_breakdowns")
        .select((col("value").count_distinct().alias("visitors"),))
        .filter(
            col("service_id").eq(service_id)
                & col("dimension").eq("visitor")
                & col("bucket").ge(collector::live_since()),
        )
        .value::<i64>("visitors")
        .await?;
    Ok(visitors.unwrap_or(0))
}

pub async fn build(service_id: u64, range: Range) -> laravel::Result<Report> {
    let (length, step) = range.window();
    let now = laravel::now().timestamp().as_second();
    let since = now - now.rem_euclid(step) + step - length;

    let mut series: Vec<Point> = (0..length / step)
        .map(|index| Point {
            at: since + index * step,
            ..Point::default()
        })
        .collect();
    let mut summary = Summary::default();
    let mut duration_ms = 0;

    let buckets = ServiceTrafficBucket::query()
        .filter(ServiceTrafficBucket::service_id.eq(service_id) & ServiceTrafficBucket::bucket.ge(since))
        .get()
        .await?;
    for bucket in buckets {
        let index = usize::try_from((bucket.bucket - since) / step).unwrap_or(usize::MAX);
        // A server clock ahead of the panel's can date requests past the last point.
        let Some(point) = series.get_mut(index) else {
            continue;
        };
        point.requests += bucket.requests;
        point.status_2xx += bucket.status_2xx;
        point.status_3xx += bucket.status_3xx;
        point.status_4xx += bucket.status_4xx;
        point.status_5xx += bucket.status_5xx;
        point.bytes_sent += bucket.bytes_sent;
        duration_ms += bucket.total_duration_ms;
    }
    for point in &series {
        summary.requests += point.requests;
        summary.status_2xx += point.status_2xx;
        summary.status_3xx += point.status_3xx;
        summary.status_4xx += point.status_4xx;
        summary.status_5xx += point.status_5xx;
        summary.bytes_sent += point.bytes_sent;
    }
    if summary.requests > 0 {
        let requests = summary.requests as f64;
        summary.error_rate = (summary.status_4xx + summary.status_5xx) as f64 / requests;
        summary.avg_latency_ms = duration_ms as f64 / requests;
    }

    Ok(Report {
        range,
        step_seconds: step,
        live_visitors: live_visitors(service_id).await?,
        summary,
        series,
        countries: top(service_id, "country", since).await?,
        regions: top(service_id, "region", since).await?,
        paths: top(service_id, "path", since).await?,
    })
}
