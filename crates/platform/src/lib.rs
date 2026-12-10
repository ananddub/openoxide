//! Platform operations over `oxos`: backups, server setup, Traefik, git
//! providers, AI clients and mTLS. It owns no database, queue or HTTP layer; callers pass
//! values in and run the long operations from their own jobs.

pub mod utils;

pub use os;
pub use os::*;
