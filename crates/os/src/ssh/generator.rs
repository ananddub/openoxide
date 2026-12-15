use ssh_key::private::{KeypairData, RsaKeypair};
use ssh_key::rand_core::{TryCryptoRng, TryRng};
use ssh_key::{Algorithm, LineEnding, PrivateKey};
use std::convert::Infallible;

/// The OS random source, adapted to the `rand_core` traits `ssh-key` expects.
///
/// `rand_core` 0.10 defines the traits but ships no OS-backed implementation,
/// so this bridges `getrandom` — the same syscall wrapper the rest of the
/// ecosystem uses — into them. `Rng` and `CryptoRng` come free via blanket
/// impls once the fallible pair is in place.
struct OsRng;

impl TryRng for OsRng {
    type Error = Infallible;

    fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
        let mut buf = [0u8; 4];
        self.try_fill_bytes(&mut buf)?;
        Ok(u32::from_ne_bytes(buf))
    }

    fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
        let mut buf = [0u8; 8];
        self.try_fill_bytes(&mut buf)?;
        Ok(u64::from_ne_bytes(buf))
    }

    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), Self::Error> {
        // A failing OS RNG means the system has no entropy source at all.
        // There is no safe fallback — generating a key from a degraded source
        // would be worse than not generating one.
        getrandom::fill(dest).expect("OS random source unavailable");
        Ok(())
    }
}

impl TryCryptoRng for OsRng {}

/// Generates an SSH keypair. Returns `(private_key, public_key)` in OpenSSH
/// format — the same encoding `ssh-keygen` emits, so stored keys and anything
/// consuming them are unaffected.
///
/// Generated in-process rather than by shelling out to `ssh-keygen`. The old
/// path wrote the private key to a temp file and read it back, which meant the
/// key touched disk before we ever saw it, and required `ssh-keygen` to be
/// installed. Both are gone; the key now exists only in memory.
///
/// `key_type` is `rsa2048` (also `rsa`) or `ed25519`. RSA time is spent
/// searching for primes; ed25519 is effectively instant.
pub fn generate_keypair(key_type: &str) -> Result<(String, String), std::io::Error> {
    let failed = |e: ssh_key::Error| std::io::Error::other(format!("could not generate {key_type} keypair: {e}"));
    let private_key = match key_type.to_ascii_lowercase().as_str() {
        "ed25519" => PrivateKey::random(&mut OsRng, Algorithm::Ed25519).map_err(failed)?,
        "rsa" | "rsa2048" => {
            let keypair = RsaKeypair::random(&mut OsRng, 2048).map_err(failed)?;
            PrivateKey::new(KeypairData::Rsa(keypair), "").map_err(failed)?
        }
        other => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("unsupported key type {other:?}: expected \"rsa2048\" or \"ed25519\""),
            ));
        }
    };

    let private_pem = private_key
        .to_openssh(LineEnding::LF)
        .map_err(|e| std::io::Error::other(format!("could not encode private key: {e}")))?
        .to_string();

    let public_openssh = private_key
        .public_key()
        .to_openssh()
        .map_err(|e| std::io::Error::other(format!("could not encode public key: {e}")))?;

    Ok((private_pem, public_openssh))
}

/// Parses an OpenSSH private key, derives the public key if omitted, and
/// returns `(public_key, sha256_fingerprint)`.
pub fn inspect_keypair(private_key: &str, public_key: &str) -> Result<(String, String), std::io::Error> {
    let invalid = |message: String| std::io::Error::new(std::io::ErrorKind::InvalidInput, message);
    let private_key = private_key.trim();
    if private_key.starts_with("-----BEGIN ") && !private_key.starts_with("-----BEGIN OPENSSH PRIVATE KEY-----") {
        return Err(invalid(
            "only OpenSSH private keys are supported, not PEM or PKCS; convert it with `ssh-keygen -p -f <file>`"
                .to_string(),
        ));
    }
    let parsed = PrivateKey::from_openssh(private_key).map_err(|e| invalid(format!("invalid private key: {e}")))?;
    if parsed.is_encrypted() {
        return Err(invalid(
            "passphrase-protected private keys are not supported; remove the passphrase with `ssh-keygen -p -f <file>`"
                .to_string(),
        ));
    }

    let derived_pub = parsed
        .public_key()
        .to_openssh()
        .map_err(|e| std::io::Error::other(format!("could not encode public key: {e}")))?;

    let resolved_pub = if public_key.trim().is_empty() {
        derived_pub
    } else {
        public_key.trim().to_string()
    };

    let fingerprint = parsed.public_key().fingerprint(ssh_key::HashAlg::Sha256).to_string();

    Ok((resolved_pub, fingerprint))
}
