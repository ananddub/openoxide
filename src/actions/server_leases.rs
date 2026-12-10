//! One install, restart or setup at a time per server. A lease left behind by a dead worker
//! expires on its own.

use laravel::model::update;
use laravel::time::{Dates, Timestamp, ToSpan};

use crate::models::Server;

/// Runs `work` while holding the server's operation lease; `None` when another operation holds it.
/// `ttl_seconds` must outlast the longest `work` can run.
pub async fn holding<T>(server_id: u64, ttl_seconds: i64, work: impl Future<Output = T>) -> laravel::Result<Option<T>> {
    let owner = laravel::str::random(32);
    let until: Timestamp = laravel::now().plus(ttl_seconds.seconds()).into();
    let free = Server::operation_lease_until.is_null() | Server::operation_lease_until.lt(laravel::now());
    let claimed = update!(Server::query().filter(Server::id.eq(server_id)).filter(free) {
        operation_owner: Some(owner.as_str()),
        operation_lease_until: Some(until),
    })
    .await?;
    if claimed == 0 {
        return Ok(None);
    }

    let output = work.await;

    update!(Server::query().filter(Server::id.eq(server_id) & Server::operation_owner.eq(owner.as_str())) {
        operation_owner: None::<String>,
        operation_lease_until: None::<Timestamp>,
    })
    .await?;

    Ok(Some(output))
}

pub fn is_held(server: &Server) -> bool {
    let now: Timestamp = laravel::now().into();
    server.operation_lease_until.is_some_and(|until| until > now)
}
