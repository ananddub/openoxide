//! Application archives uploaded for a Drop deployment: what they may contain, and where the build
//! starts inside them. Everything is checked before an archive is kept and again before it is
//! unpacked on a host.

use std::io::Read;

use flate2::read::{DeflateDecoder, GzDecoder};

use super::detect;

/// What a browser may upload.
pub const MAX_ARCHIVE_BYTES: usize = 100 * 1024 * 1024;
/// A small archive can declare far more data than it holds.
const MAX_UNPACKED_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const MAX_ENTRIES: usize = 100_000;
const MAX_NAME_BYTES: usize = 4096;
const TAR_BLOCK: usize = 512;
const MAX_MANIFEST_BYTES: u64 = 64 * 1024;

const NOT_AN_ARCHIVE: &str = "Upload a .zip, .tar, .tar.gz or .tgz archive.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveKind {
    Zip,
    Tar,
    TarGz,
}

impl ArchiveKind {
    /// Decided by the file's first bytes, never by its name.
    pub fn detect(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(b"PK\x03\x04") {
            Some(Self::Zip)
        } else if bytes.starts_with(&[0x1f, 0x8b]) {
            Some(Self::TarGz)
        } else if bytes.get(257..262) == Some(b"ustar".as_slice()) {
            Some(Self::Tar)
        } else {
            None
        }
    }

    /// The kind a stored archive's name says it is.
    pub fn of_path(path: &str) -> Option<Self> {
        [Self::Zip, Self::TarGz, Self::Tar]
            .into_iter()
            .find(|kind| path.ends_with(&format!(".{}", kind.extension())))
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Zip => "zip",
            Self::Tar => "tar",
            Self::TarGz => "tar.gz",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Inspected {
    pub kind: ArchiveKind,
    /// The one directory everything unpacks into, when there is one.
    pub root: Option<String>,
    /// The framework preset the project's manifest files point to.
    pub framework: Option<&'static str>,
}

/// Where a build starts, relative to the archive's root. Refused when it can leave the archive.
pub fn build_path(path: &str) -> Result<String, String> {
    let path = path.trim().trim_matches('/');
    let parts = components(path, "Build path")?;
    Ok(parts.join("/"))
}

/// `name` split into the directories and file it names; `.` parts and empty parts are dropped.
fn components<'a>(name: &'a str, what: &str) -> Result<Vec<&'a str>, String> {
    let refused = |reason: &str| Err(format!("{what} \"{}\" {reason}.", name.escape_debug()));
    if name.len() > MAX_NAME_BYTES {
        return refused("is too long");
    }
    if name.contains(['\\', '\0']) {
        return refused("contains a backslash or NUL byte");
    }
    if name.starts_with('/') {
        return refused("is absolute");
    }
    let parts: Vec<&str> = name
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();
    if parts.contains(&"..") {
        return refused("leaves the archive");
    }
    if parts.first().is_some_and(|part| part.len() == 2 && part.ends_with(':')) {
        return refused("names a drive");
    }
    Ok(parts)
}

/// Collects what the entries say about the archive as a whole.
#[derive(Default)]
struct Survey {
    entries: usize,
    unpacked: u64,
    first: Option<String>,
    mixed: bool,
    /// Manifest files near the top of the archive, by their full path.
    manifests: Vec<(String, String)>,
}

impl Survey {
    fn entry(&mut self, name: &str, directory: bool, size: u64) -> Result<(), String> {
        self.entries += 1;
        self.unpacked = self.unpacked.saturating_add(size);
        if self.entries > MAX_ENTRIES {
            return Err("The archive holds too many files.".to_string());
        }
        if self.unpacked > MAX_UNPACKED_BYTES {
            return Err("The archive unpacks to more than 2 GB.".to_string());
        }
        let parts = components(name, "Archive entry")?;
        let Some(first) = parts.first() else {
            return Ok(());
        };
        // Archivers add these beside the project; they are not part of it.
        if *first == "__MACOSX" || *first == "pax_global_header" || parts.last() == Some(&".DS_Store") {
            return Ok(());
        }
        if parts.len() == 1 && !directory {
            self.mixed = true;
        }
        match &self.first {
            Some(root) if root != first => self.mixed = true,
            Some(_) => {}
            None => self.first = Some((*first).to_string()),
        }
        Ok(())
    }

    /// Whether the entry is a small manifest file at the top of the project, whose content is wanted.
    fn wants(name: &str, size: u64) -> bool {
        let parts: Vec<&str> = name
            .split('/')
            .filter(|part| !part.is_empty() && *part != ".")
            .collect();
        size <= MAX_MANIFEST_BYTES
            && (1..=2).contains(&parts.len())
            && parts.last().is_some_and(|file| detect::MANIFESTS.contains(file))
    }

    fn manifest(&mut self, name: &str, content: &[u8]) {
        self.manifests.push((
            name.trim_start_matches("./").to_string(),
            String::from_utf8_lossy(content).into_owned(),
        ));
    }

    fn finish(self, kind: ArchiveKind) -> Result<Inspected, String> {
        if self.entries == 0 || self.first.is_none() {
            return Err("The archive is empty.".to_string());
        }
        let root = self.first.filter(|_| !self.mixed);
        // The project's files sit beside each other: in the one directory, or at the top.
        let prefix = root.as_deref().map(|root| format!("{root}/")).unwrap_or_default();
        let manifests: Vec<(String, String)> = self
            .manifests
            .into_iter()
            .filter_map(|(name, content)| {
                let file = name.strip_prefix(&prefix)?;
                (!file.contains('/')).then(|| (file.to_string(), content))
            })
            .collect();
        Ok(Inspected {
            kind,
            root,
            framework: detect::detect_framework(&manifests),
        })
    }
}

/// A symbolic link may point anywhere inside the archive, but not out of it.
fn check_link(name: &str, target: &str) -> Result<(), String> {
    let mut depth = components(name, "Archive entry")?.len().saturating_sub(1) as i64;
    if target.starts_with('/') || target.contains(['\\', '\0']) {
        return Err(format!(
            "The link \"{}\" points outside the archive.",
            name.escape_debug()
        ));
    }
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => depth -= 1,
            _ => depth += 1,
        }
        if depth < 0 {
            return Err(format!(
                "The link \"{}\" points outside the archive.",
                name.escape_debug()
            ));
        }
    }
    Ok(())
}

pub fn inspect(bytes: &[u8]) -> Result<Inspected, String> {
    match ArchiveKind::detect(bytes).ok_or(NOT_AN_ARCHIVE)? {
        ArchiveKind::Zip => inspect_zip(bytes),
        ArchiveKind::Tar => inspect_tar(bytes, ArchiveKind::Tar),
        ArchiveKind::TarGz => inspect_tar(GzDecoder::new(bytes), ArchiveKind::TarGz),
    }
}

fn le16(bytes: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?) as usize)
}

fn le32(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as u64)
}

fn inspect_zip(bytes: &[u8]) -> Result<Inspected, String> {
    let broken = || "The zip archive is damaged.".to_string();
    let end = bytes
        .windows(4)
        .rposition(|window| window == b"PK\x05\x06")
        .filter(|end| bytes.len() - end <= 22 + u16::MAX as usize)
        .ok_or_else(broken)?;
    let count = le16(bytes, end + 10).ok_or_else(broken)?;
    let mut at = le32(bytes, end + 16).ok_or_else(broken)? as usize;
    if count == 0xFFFF || at == 0xFFFF_FFFF {
        return Err("Zip64 archives are not supported. Upload a .tar.gz instead.".to_string());
    }

    let mut survey = Survey::default();
    for _ in 0..count {
        if bytes.get(at..at + 4) != Some(b"PK\x01\x02".as_slice()) {
            return Err(broken());
        }
        let host = *bytes.get(at + 5).ok_or_else(broken)?;
        let flags = le16(bytes, at + 8).ok_or_else(broken)?;
        let method = le16(bytes, at + 10).ok_or_else(broken)?;
        let compressed = le32(bytes, at + 20).ok_or_else(broken)? as usize;
        let size = le32(bytes, at + 24).ok_or_else(broken)?;
        let name_len = le16(bytes, at + 28).ok_or_else(broken)?;
        let extra_len = le16(bytes, at + 30).ok_or_else(broken)?;
        let comment_len = le16(bytes, at + 32).ok_or_else(broken)?;
        let attributes = le32(bytes, at + 38).ok_or_else(broken)?;
        let name = bytes.get(at + 46..at + 46 + name_len).ok_or_else(broken)?;
        let name = String::from_utf8_lossy(name);

        if flags & 1 != 0 {
            return Err("Encrypted zip archives are not supported.".to_string());
        }
        // A link is a file whose content is its target, which is not read here.
        if host == 3 && (attributes >> 16) & 0o170000 == 0o120000 {
            return Err(format!(
                "The zip holds a symbolic link (\"{}\"). Upload a .tar.gz, or remove the link.",
                name.escape_debug()
            ));
        }
        survey.entry(&name, name.ends_with('/'), size)?;
        if !name.ends_with('/') && Survey::wants(&name, size) {
            let local = le32(bytes, at + 42).ok_or_else(broken)? as usize;
            if let Some(content) = zip_content(bytes, local, method, compressed, size as usize) {
                survey.manifest(&name, &content);
            }
        }
        at += 46 + name_len + extra_len + comment_len;
    }
    survey.finish(ArchiveKind::Zip)
}

/// A small entry's content, when it is stored or deflated.
fn zip_content(bytes: &[u8], local: usize, method: usize, compressed: usize, size: usize) -> Option<Vec<u8>> {
    if bytes.get(local..local + 4)? != b"PK\x03\x04" {
        return None;
    }
    let start = local + 30 + le16(bytes, local + 26)? + le16(bytes, local + 28)?;
    let raw = bytes.get(start..start.checked_add(compressed)?)?;
    match method {
        0 => Some(raw.to_vec()),
        8 => {
            let mut content = Vec::with_capacity(size);
            DeflateDecoder::new(raw)
                .take(MAX_MANIFEST_BYTES)
                .read_to_end(&mut content)
                .ok()?;
            Some(content)
        }
        _ => None,
    }
}

fn field(block: &[u8], range: std::ops::Range<usize>) -> String {
    let bytes = &block[range];
    let end = bytes.iter().position(|byte| *byte == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

fn octal(block: &[u8], range: std::ops::Range<usize>) -> Result<u64, String> {
    let text = field(block, range);
    let text = text.trim();
    if text.is_empty() {
        return Ok(0);
    }
    u64::from_str_radix(text, 8).map_err(|_| "The tar archive is damaged.".to_string())
}

fn skip(reader: &mut impl Read, bytes: u64) -> Result<(), String> {
    match std::io::copy(&mut reader.take(bytes), &mut std::io::sink()) {
        Ok(copied) if copied == bytes => Ok(()),
        _ => Err("The archive is truncated or damaged.".to_string()),
    }
}

fn read_data(reader: &mut impl Read, size: u64) -> Result<Vec<u8>, String> {
    if size > 64 * 1024 {
        return Err("The tar archive is damaged.".to_string());
    }
    let padded = size.div_ceil(TAR_BLOCK as u64) * TAR_BLOCK as u64;
    let mut data = Vec::new();
    match reader.take(padded).read_to_end(&mut data) {
        Ok(read) if read as u64 == padded => {
            data.truncate(size as usize);
            Ok(data)
        }
        _ => Err("The archive is truncated or damaged.".to_string()),
    }
}

/// The `path` and `linkpath` a pax header overrides; any other override that changes how the
/// entry is read is refused.
fn pax_records(data: &[u8]) -> Result<(Option<String>, Option<String>), String> {
    let (mut path, mut link) = (None, None);
    let mut rest = data;
    while !rest.is_empty() {
        let space = rest
            .iter()
            .position(|byte| *byte == b' ')
            .ok_or("The tar archive is damaged.")?;
        let length: usize = std::str::from_utf8(&rest[..space])
            .ok()
            .and_then(|length| length.parse().ok())
            .filter(|length| (space + 1..=rest.len()).contains(length))
            .ok_or("The tar archive is damaged.")?;
        let record = String::from_utf8_lossy(&rest[space + 1..length])
            .trim_end_matches('\n')
            .to_string();
        rest = &rest[length..];
        match record.split_once('=') {
            Some(("path", value)) => path = Some(value.to_string()),
            Some(("linkpath", value)) => link = Some(value.to_string()),
            Some(("size", _)) => return Err("The tar archive uses an unsupported size field.".to_string()),
            _ => {}
        }
    }
    Ok((path, link))
}

fn inspect_tar(mut reader: impl Read, kind: ArchiveKind) -> Result<Inspected, String> {
    let damaged = || "The archive is truncated or damaged.".to_string();
    let mut survey = Survey::default();
    let (mut long_name, mut long_link): (Option<String>, Option<String>) = (None, None);
    let mut first_block = true;

    loop {
        let mut block = [0u8; TAR_BLOCK];
        if reader.read_exact(&mut block).is_err() {
            // An archive may stop without its zero blocks, but not before it started.
            if first_block {
                return Err(NOT_AN_ARCHIVE.to_string());
            }
            break;
        }
        if block.iter().all(|byte| *byte == 0) {
            break;
        }
        if first_block && &block[257..262] != b"ustar" {
            return Err(NOT_AN_ARCHIVE.to_string());
        }
        first_block = false;

        let size = octal(&block, 124..136)?;
        let typeflag = block[156];
        let padded = size.div_ceil(TAR_BLOCK as u64) * TAR_BLOCK as u64;
        match typeflag {
            b'L' | b'K' => {
                let data = read_data(&mut reader, size)?;
                let value = field(&data, 0..data.len());
                if typeflag == b'L' {
                    long_name = Some(value);
                } else {
                    long_link = Some(value);
                }
                continue;
            }
            b'x' => {
                let (path, link) = pax_records(&read_data(&mut reader, size)?)?;
                long_name = path.or(long_name);
                long_link = link.or(long_link);
                continue;
            }
            b'g' => {
                skip(&mut reader, padded)?;
                continue;
            }
            _ => {}
        }

        let mut name = field(&block, 0..100);
        let prefix = field(&block, 345..500);
        if !prefix.is_empty() {
            name = format!("{prefix}/{name}");
        }
        let name = long_name.take().unwrap_or(name);
        let link = long_link.take().unwrap_or_else(|| field(&block, 157..257));

        match typeflag {
            b'0' | 0 | b'7' => {
                survey.entry(&name, false, size)?;
                if Survey::wants(&name, size) {
                    let content = read_data(&mut reader, size)?;
                    survey.manifest(&name, &content);
                    continue;
                }
            }
            b'5' => survey.entry(&name, true, 0)?,
            b'2' => {
                survey.entry(&name, false, 0)?;
                check_link(&name, &link)?;
            }
            b'1' => return Err(format!("The archive holds a hard link (\"{}\").", name.escape_debug())),
            _ => {
                return Err(format!(
                    "The archive holds a special file (\"{}\").",
                    name.escape_debug()
                ));
            }
        }
        skip(&mut reader, padded).map_err(|_| damaged())?;
    }
    survey.finish(kind)
}

/// Removes a stored archive. A leftover file is only wasted space, so a failure is logged and not
/// returned.
pub async fn forget(path: &str) {
    if let Err(error) = laravel::storage::delete(path).await {
        tracing::warn!(%path, %error, "could not remove an uploaded archive");
    }
}
