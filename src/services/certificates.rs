//! Self-signed certificates, and installing stored pairs for a server's Traefik.

use cronexpr::jiff;
use laravel::time::Timestamp;
use os::OsCli;
use os::exec::CommandExecutor;
use os::file::FileMode;
use rcgen::{CertificateParams, KeyPair, date_time_ymd};
use x509_parser::pem::parse_x509_pem;

use crate::models::{Certificate, Server};
use crate::services::agent::types::{TRAEFIK_CONTAINER_DIR, TRAEFIK_HOST_DIR};
use crate::services::routing::valid_host;
use crate::services::server_executor::ServerExecutor;

const SELF_SIGNED_DAYS: i64 = 90;

pub struct Pair {
    pub certificate: String,
    pub private_key: String,
}

/// The first certificate's `notAfter`; `None` when it cannot be read.
pub fn expiry(certificate_pem: &str) -> Option<Timestamp> {
    let (_, pem) = parse_x509_pem(certificate_pem.as_bytes()).ok()?;
    let seconds = pem.parse_x509().ok()?.validity().not_after.timestamp();
    Timestamp::from_second(seconds).ok()
}

/// Splits a comma or space separated list of host names, allowing a leading `*.`.
pub fn parse_domains(domains: &str) -> Option<Vec<String>> {
    let names: Vec<String> = domains
        .split([',', ' ', '\n'])
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    let valid = names
        .iter()
        .all(|name| name.is_ascii() && valid_host(name.strip_prefix("*.").unwrap_or(name)));
    (valid && !names.is_empty()).then_some(names)
}

pub fn self_signed(domains: &str) -> Result<Pair, String> {
    let names = parse_domains(domains).ok_or("Enter at least one valid domain.")?;
    let mut params = CertificateParams::new(names.clone()).map_err(|error| error.to_string())?;
    params
        .distinguished_name
        .push(rcgen::DnType::CommonName, names[0].as_str());
    let date = |days: i64| {
        let at = jiff::Timestamp::now() + jiff::SignedDuration::from_hours(days * 24);
        let date = at.to_zoned(jiff::tz::TimeZone::UTC).date();
        date_time_ymd(i32::from(date.year()), date.month() as u8, date.day() as u8)
    };
    params.not_before = date(-1);
    params.not_after = date(SELF_SIGNED_DAYS);
    let key = KeyPair::generate().map_err(|error| error.to_string())?;
    let certificate = params.self_signed(&key).map_err(|error| error.to_string())?;

    Ok(Pair {
        certificate: certificate.pem(),
        private_key: key.serialize_pem(),
    })
}

fn name(certificate_id: u64) -> String {
    format!("openoxide-cert-{certificate_id}")
}

/// The Traefik file-provider entry for an installed pair, as the proxy container sees its paths.
pub fn tls_config(certificate_id: u64) -> String {
    let dir = format!("{TRAEFIK_CONTAINER_DIR}/certs/{}", name(certificate_id));
    format!("tls:\n  certificates:\n    - certFile: {dir}/fullchain.pem\n      keyFile: {dir}/privkey.pem\n")
}

/// Checks the pair on the server, writes it and points Traefik at it. Traefik reloads by itself.
pub async fn install(server: &Server, certificate: &Certificate) -> Result<(), String> {
    let executor = ServerExecutor::new(server)?.command_executor().await?;
    let cli = OsCli::new(&executor);
    let private_key = certificate.private_key_encrypted.as_str();
    cli.crypto()
        .certificate(certificate.certificate_data.as_str())
        .validate_with_key(private_key)
        .run()
        .await
        .map_err(|error| format!("The certificate was rejected: {error}"))?;

    let name = name(certificate.id);
    let dir = format!("{TRAEFIK_HOST_DIR}/certs/{name}");
    let dynamic = format!("{TRAEFIK_HOST_DIR}/dynamic");
    // The key's directory is private because the gRPC host's `tee` cannot set a file mode.
    let private = FileMode::OwnerReadWriteExecute;
    for (path, mode) in [(&dir, Some(private)), (&dynamic, None)] {
        let create = cli.dir_api().dir(path.as_str()).create().with_parents();
        match mode {
            Some(mode) => create.mode(mode).run().await,
            None => create.run().await,
        }
        .map_err(|error| format!("Could not create {path}: {error}"))?;
    }
    let public = FileMode::OwnerReadWriteGroupReadWorldRead;
    let files = [
        (
            format!("{dir}/fullchain.pem"),
            format!("{}\n", certificate.certificate_data.trim_end()),
            public,
        ),
        (
            format!("{dir}/privkey.pem"),
            format!("{}\n", private_key.trim_end()),
            FileMode::OwnerReadWrite,
        ),
        // Last, so Traefik is only pointed at files that are already there.
        (format!("{dynamic}/{name}.yml"), tls_config(certificate.id), public),
    ];
    for (path, content, mode) in files {
        write(&executor, &cli, &path, &content, mode)
            .await
            .map_err(|error| format!("Could not write {path}: {error}"))?;
    }
    Ok(())
}

/// Atomic with the file's mode over SSH; the gRPC host allows only a plain `tee`.
async fn write(
    executor: &CommandExecutor,
    cli: &OsCli<'_>,
    path: &str,
    content: &str,
    mode: FileMode,
) -> Result<(), os::exec::ExecError> {
    if matches!(executor, CommandExecutor::Agent(_)) {
        return executor.write_file_bytes(path, content.as_bytes()).await.map(drop);
    }
    cli.file_api()
        .file(path)
        .write_stdin()
        .atomic()
        .mode(mode)
        .execute(content)
        .await
}

pub async fn remove(server: &Server, certificate_id: u64) -> Result<(), String> {
    let executor = ServerExecutor::new(server)?.command_executor().await?;
    let cli = OsCli::new(&executor);
    let name = name(certificate_id);
    let dir = format!("{TRAEFIK_HOST_DIR}/certs/{name}");
    // The config goes first, so Traefik never points at missing files.
    let config = format!("{TRAEFIK_HOST_DIR}/dynamic/{name}.yml");
    cli.file_api()
        .file(config.as_str())
        .delete()
        .run()
        .await
        .map_err(|error| format!("Could not remove {config}: {error}"))?;
    cli.dir_api()
        .dir(dir.as_str())
        .delete()
        .run()
        .await
        .map_err(|error| format!("Could not remove {dir}: {error}"))?;
    Ok(())
}
