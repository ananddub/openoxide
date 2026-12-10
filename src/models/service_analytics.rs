use laravel::model::model;

/// One minute of a service's traffic.
#[model]
pub struct ServiceTrafficBucket {
    pub id: u64,
    pub service_id: u64,
    pub bucket: i64,
    pub requests: i64,
    pub status_2xx: i64,
    pub status_3xx: i64,
    pub status_4xx: i64,
    pub status_5xx: i64,
    pub bytes_sent: i64,
    pub total_duration_ms: i64,
}

/// Five minutes of traffic for one country, region or path.
#[model]
pub struct ServiceTrafficBreakdown {
    pub id: u64,
    pub service_id: u64,
    pub bucket: i64,
    pub dimension: String,
    pub value: String,
    pub requests: i64,
    pub bytes_sent: i64,
}

/// How far a server's access log has been ingested. The anchor is a hash of the last ingested line,
/// so a rotated or truncated file is noticed.
#[model]
pub struct AccessLogCursor {
    pub id: u64,
    pub server_id: u64,
    pub path: String,
    pub position: i64,
    pub anchor_length: i64,
    pub anchor_hash: String,
}
