pub(crate) mod build;
pub(crate) mod exec;
mod mapping;
pub(crate) mod mutations;
mod socket;
mod transport;

pub use mapping::{ResponseShape, encode_query_public, map_cli_args};
pub use socket::{DockerIo, DockerSocket};
pub use transport::DockerApi;

pub const API_VERSION: &str = "v1.52";

/// Returns whether a CLI command has a concrete Engine API v1.52 mapping.
///
/// This is intentionally kept beside the dispatcher so callers can reject
/// unsupported `.api()` requests before dispatching to the local Engine API.
pub fn supports_command(args: &[String]) -> bool {
    let is_exec =
        args.first().map(String::as_str) == Some("container") && args.get(1).map(String::as_str) == Some("exec");
    let is_build =
        args.first().map(String::as_str) == Some("image") && args.get(1).map(String::as_str) == Some("build");
    is_exec || is_build || mutations::handles(args) || mapping::map_cli_args(args).is_some()
}

#[cfg(test)]
#[path = "mod_test.rs"]
mod tests;
