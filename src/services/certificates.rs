//! Self-signed certificates, and installing stored pairs for a server's Traefik.

use cronexpr::jiff;
use laravel::time::Timestamp;
use os::OsCli;
use os::file::FileMode;
use platform::utils::traefik::dynamic::DynamicConfig;
use rcgen::{CertificateParams, KeyPair, date_time_ymd};
use rustls::crypto::ring::sign::any_supported_type;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use x509_parser::pem::parse_x509_pem;
use x509_parser::prelude::{FromDer, SubjectPublicKeyInfo, X509Certificate};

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

/// Why an uploaded pair cannot be served; the variant names the input at fault.
pub enum PairError {
    Certificate(&'static str),
    PrivateKey(&'static str),
}

/// Checks that both PEMs parse and that the key belongs to the first (leaf) certificate.
pub fn check_pair(certificate_pem: &str, private_key_pem: &str) -> Result<(), PairError> {
    const BAD_CERTIFICATE: PairError = PairError::Certificate("Certificate chain must be a valid PEM certificate.");
    const BAD_KEY: PairError = PairError::PrivateKey(
        "Private key must be an unencrypted PEM key: RSA (2048 bits or more), ECDSA P-256 or P-384, or Ed25519.",
    );

    let chain = CertificateDer::pem_slice_iter(certificate_pem.as_bytes())
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| BAD_CERTIFICATE)?;
    let mut parsed = chain.iter().map(|der| X509Certificate::from_der(der));
    let (_, leaf) = parsed.next().and_then(Result::ok).ok_or(BAD_CERTIFICATE)?;
    if parsed.any(|certificate| certificate.is_err()) {
        return Err(BAD_CERTIFICATE);
    }

    let key = PrivateKeyDer::from_pem_slice(private_key_pem.as_bytes()).map_err(|_| BAD_KEY)?;
    let public_der = any_supported_type(&key)
        .ok()
        .and_then(|signer| signer.public_key().map(|public| public.to_vec()))
        .ok_or(BAD_KEY)?;
    let (_, public) = SubjectPublicKeyInfo::from_der(&public_der).map_err(|_| BAD_KEY)?;
    if public.subject_public_key.data != leaf.public_key().subject_public_key.data {
        return Err(PairError::PrivateKey("The private key does not match the certificate."));
    }
    Ok(())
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

/// The pair's directory under Traefik's `certs`: the chosen directory inside one owned by this
/// certificate, so removal takes everything and two certificates never share files.
pub fn certificate_dir(certificate_id: u64, certificate_path: &str) -> Result<String, String> {
    let safe = !certificate_path.is_empty() && certificate_path.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    if !safe {
        return Err(format!(
            "The certificate directory \"{certificate_path}\" may hold only letters, numbers and hyphens."
        ));
    }
    Ok(format!("{}/{certificate_path}", name(certificate_id)))
}

/// The Traefik file-provider entry for an installed pair, as the proxy container sees its paths.
pub fn tls_config(certificate_dir: &str) -> String {
    let dir = format!("{TRAEFIK_CONTAINER_DIR}/certs/{certificate_dir}");
    DynamicConfig::new()
        .certificate(format!("{dir}/fullchain.pem"), format!("{dir}/privkey.pem"))
        .render()
        .expect("a config with a certificate is never empty")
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
    let relative = certificate_dir(certificate.id, &certificate.certificate_path)?;
    let dir = format!("{TRAEFIK_HOST_DIR}/certs/{relative}");
    let dynamic = format!("{TRAEFIK_HOST_DIR}/dynamic");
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
        (format!("{dynamic}/{name}.yml"), tls_config(&relative), public),
    ];
    for (path, content, mode) in files {
        cli.file_api()
            .file(path.as_str())
            .write_stdin()
            .atomic()
            .mode(mode)
            .execute(content)
            .await
            .map_err(|error| format!("Could not write {path}: {error}"))?;
    }
    Ok(())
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
