use crate::utils::rclone::RcloneTarget;
use os::string_enum;

string_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum DestinationProvider {
        default = S3;

        S3 => "S3",
        Aws => "AWS",
        R2 => "R2",
        CloudflareR2 => "CLOUDFLARE_R2",
        Backblaze => "BACKBLAZE",
        B2 => "B2",
        Minio => "MINIO",
        Wasabi => "WASABI",
        Custom => "CUSTOM",
        Gcs => "GCS",
        Gcp => "GCP",
        Google => "GOOGLE",
        DoSpaces => "DO_SPACES",
        DigitalOcean => "DIGITALOCEAN",
        Spaces => "SPACES",
    }
}

/// What rclone appends to an encrypted object's name. Object keys keep it, so they name what is in the
/// bucket and say how to read it back.
pub const ENCRYPTED_SUFFIX: &str = ".bin";

/// How every client of a destination addresses its bucket (`endpoint/bucket/key`). The connection
/// test uses it too, so that it cannot pass for an address backups do not use.
pub const FORCE_PATH_STYLE: bool = true;

#[derive(Debug, Clone)]
pub struct S3Destination {
    pub access_key: String,
    pub secret_key: String,
    pub bucket: String,
    pub region: String,
    pub endpoint: String,
    pub provider: Option<String>,
    /// Needed to read or write objects whose key ends in [`ENCRYPTED_SUFFIX`].
    pub passphrase: Option<String>,
}

impl S3Destination {
    /// Where an object's contents are read and written, decrypting when its key says so. Listing and
    /// deleting use [`Self::to_rclone_target`], which sees the bucket as it is.
    pub fn to_object_target(&self, object_key: &str) -> RcloneTarget {
        match (object_key.strip_suffix(ENCRYPTED_SUFFIX), &self.passphrase) {
            (Some(path), Some(passphrase)) => RcloneTarget::Crypt {
                wrapped: Box::new(self.to_rclone_target("")),
                passphrase: passphrase.clone(),
                path: path.to_string(),
            },
            _ => self.to_rclone_target(object_key),
        }
    }

    pub fn to_rclone_target(&self, path: &str) -> RcloneTarget {
        let provider = DestinationProvider::from(self.provider.as_deref().unwrap_or_default());
        let rclone_provider = match provider {
            DestinationProvider::S3 | DestinationProvider::Aws if self.endpoint.trim().is_empty() => "AWS",
            DestinationProvider::R2 | DestinationProvider::CloudflareR2 => "Cloudflare",
            DestinationProvider::DoSpaces | DestinationProvider::DigitalOcean | DestinationProvider::Spaces => {
                "DigitalOcean"
            }
            // rclone's s3 backend knows these gateways natively.
            DestinationProvider::Minio => "Minio",
            DestinationProvider::Wasabi => "Wasabi",
            // Everything else (Backblaze via its S3 endpoint, GCS interop,
            // and arbitrary custom gateways) is generic S3 with an explicit
            // endpoint — rclone's "Other".
            DestinationProvider::Backblaze
            | DestinationProvider::B2
            | DestinationProvider::Custom
            | DestinationProvider::Gcs
            | DestinationProvider::Gcp
            | DestinationProvider::Google
            | DestinationProvider::S3
            | DestinationProvider::Aws => "Other",
        };
        RcloneTarget::S3 {
            provider: rclone_provider.to_string(),
            access_key_id: self.access_key.clone(),
            secret_access_key: self.secret_key.clone(),
            bucket: self.bucket.clone(),
            region: self.region.clone(),
            endpoint: self.endpoint.clone(),
            path: path.to_string(),
            force_path_style: FORCE_PATH_STYLE,
            no_check_bucket: true,
        }
    }
}
