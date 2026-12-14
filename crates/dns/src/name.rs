pub(crate) fn trim_dot(name: &str) -> &str {
    name.trim().trim_end_matches('.')
}

/// The part of `name` left of the zone apex; empty at the apex.
pub(crate) fn relative<'a>(name: &'a str, zone: &str) -> &'a str {
    let name = trim_dot(name);
    let zone = trim_dot(zone);
    if name == zone || name == "@" {
        return "";
    }
    name.strip_suffix(zone)
        .and_then(|head| head.strip_suffix('.'))
        .unwrap_or(name)
}

pub(crate) fn fqdn(label: &str, zone: &str) -> String {
    let zone = trim_dot(zone);
    match label.trim() {
        "" | "." | "@" => zone.to_string(),
        label => format!("{label}.{zone}"),
    }
}

/// Splits `"10 mail.example.com"` into the priority and the rest.
pub(crate) fn split_priority(content: &str) -> (Option<u16>, &str) {
    let content = content.trim();
    if let Some((head, rest)) = content.split_once(char::is_whitespace)
        && let Ok(priority) = head.parse()
    {
        return (Some(priority), rest.trim());
    }
    (None, content)
}

pub(crate) fn quote_txt(record_type: &str, content: &str) -> String {
    let content = content.trim();
    if record_type != "TXT" || (content.len() >= 2 && content.starts_with('"') && content.ends_with('"')) {
        return content.to_string();
    }
    format!("\"{}\"", content.replace('\\', "\\\\").replace('"', "\\\""))
}

pub(crate) fn unquote_txt(content: &str) -> String {
    let content = content.trim();
    match content.strip_prefix('"').and_then(|rest| rest.strip_suffix('"')) {
        // Several strings (`"a" "b"`, as long DKIM keys are stored) are kept as they are.
        Some(inner) if !inner.replace("\\\\", "").replace("\\\"", "").contains('"') => {
            inner.replace("\\\"", "\"").replace("\\\\", "\\")
        }
        _ => content.to_string(),
    }
}

#[cfg(test)]
#[path = "name_test.rs"]
mod tests;
