use std::net::IpAddr;

use maxminddb::{Reader, geoip2};

pub const UNKNOWN: &str = "Unknown";
pub const PRIVATE: &str = "Private";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    pub country: String,
    /// `US-CA`, known only with a city-level database.
    pub region: Option<String>,
}

/// Resolves locations; works without a database, which only leaves more of them `Unknown`.
pub struct Geo {
    database: Option<Reader<Vec<u8>>>,
}

impl Geo {
    pub fn open(path: Option<&str>) -> Self {
        let database = path.filter(|path| !path.trim().is_empty()).and_then(|path| {
            Reader::open_readfile(path)
                .inspect_err(|error| tracing::warn!(path, %error, "GeoIP database was not loaded"))
                .ok()
        });
        Self { database }
    }

    pub fn locate(&self, country_header: Option<&str>, ips: &[IpAddr]) -> Location {
        let public = ips.iter().map(IpAddr::to_canonical).find(|ip| is_public(*ip));
        let found = public.and_then(|ip| self.lookup(ip));
        // Cloudflare sends `XX` when it does not know.
        let header = country_header
            .map(|code| code.trim().to_ascii_uppercase())
            .filter(|code| code.len() == 2 && code != "XX" && code.bytes().all(|b| b.is_ascii_alphanumeric()));

        let country = match (header, &found) {
            (Some(code), _) => code,
            (None, Some(location)) => location.country.clone(),
            (None, None) if public.is_none() && !ips.is_empty() => PRIVATE.to_string(),
            (None, None) => UNKNOWN.to_string(),
        };
        let region = found
            .filter(|location| location.country == country)
            .and_then(|location| location.region);

        Location { country, region }
    }

    fn lookup(&self, ip: IpAddr) -> Option<Location> {
        let record: geoip2::City = self.database.as_ref()?.lookup(ip).ok()?.decode().ok()??;
        let country = record.country.iso_code?.to_string();
        let region = record
            .subdivisions
            .first()
            .and_then(|subdivision| subdivision.iso_code)
            .map(|code| format!("{country}-{code}"));
        Some(Location { country, region })
    }
}

fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [first, second, ..] = ip.octets();
            let carrier_nat = first == 100 && (64..128).contains(&second);
            !(ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                || ip.is_unspecified()
                || ip.is_broadcast()
                || carrier_nat)
        }
        IpAddr::V6(ip) => {
            !(ip.is_loopback() || ip.is_unspecified() || ip.is_unique_local() || ip.is_unicast_link_local())
        }
    }
}
