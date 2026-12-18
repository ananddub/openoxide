use super::entrypoint::Scheme;

#[derive(Debug, Clone)]
pub enum Middleware {
    StripPrefix {
        name: String,
        prefixes: Vec<String>,
    },

    AddPrefix {
        name: String,
        prefix: String,
    },

    RedirectScheme {
        name: String,
        scheme: Scheme,
        permanent: bool,
    },

    RedirectRegex {
        name: String,
        regex: String,
        replacement: String,
        permanent: bool,
    },

    BasicAuth {
        name: String,
        users: Vec<(String, String)>,
    },

    Compress {
        name: String,
    },

    RequestHeaders {
        name: String,
        headers: Vec<(String, String)>,
    },

    ResponseHeaders {
        name: String,
        headers: Vec<(String, String)>,
    },

    RateLimit {
        name: String,
        average: i64,
        burst: i64,
    },

    IpAllowList {
        name: String,
        source_ranges: Vec<String>,
    },

    Custom {
        name: String,
    },
}

impl Middleware {
    pub fn labels(&self) -> Vec<(String, String)> {
        match self {
            Middleware::StripPrefix { name, prefixes } => vec![(
                format!("traefik.http.middlewares.{name}.stripprefix.prefixes"),
                prefixes.join(","),
            )],

            Middleware::AddPrefix { name, prefix } => vec![(
                format!("traefik.http.middlewares.{name}.addprefix.prefix"),
                prefix.clone(),
            )],

            Middleware::RedirectScheme {
                name,
                scheme,
                permanent,
            } => vec![
                (
                    format!("traefik.http.middlewares.{name}.redirectscheme.scheme"),
                    scheme.to_string(),
                ),
                (
                    format!("traefik.http.middlewares.{name}.redirectscheme.permanent"),
                    permanent.to_string(),
                ),
            ],

            Middleware::RedirectRegex {
                name,
                regex,
                replacement,
                permanent,
            } => vec![
                (
                    format!("traefik.http.middlewares.{name}.redirectregex.regex"),
                    regex.clone(),
                ),
                (
                    format!("traefik.http.middlewares.{name}.redirectregex.replacement"),
                    replacement.clone(),
                ),
                (
                    format!("traefik.http.middlewares.{name}.redirectregex.permanent"),
                    permanent.to_string(),
                ),
            ],

            Middleware::BasicAuth { name, users } => vec![(
                format!("traefik.http.middlewares.{name}.basicauth.users"),
                users
                    .iter()
                    .map(|(username, password)| format!("{username}:{}", password.replace('$', "$$")))
                    .collect::<Vec<_>>()
                    .join(","),
            )],

            Middleware::Compress { name } => vec![(format!("traefik.http.middlewares.{name}.compress"), "true".into())],

            Middleware::RequestHeaders { name, headers } => headers
                .iter()
                .map(|(k, v)| {
                    (
                        format!("traefik.http.middlewares.{name}.headers.customrequestheaders.{k}"),
                        v.clone(),
                    )
                })
                .collect(),

            Middleware::ResponseHeaders { name, headers } => headers
                .iter()
                .map(|(k, v)| {
                    (
                        format!("traefik.http.middlewares.{name}.headers.customresponseheaders.{k}"),
                        v.clone(),
                    )
                })
                .collect(),

            Middleware::RateLimit { name, average, burst } => vec![
                (
                    format!("traefik.http.middlewares.{name}.ratelimit.average"),
                    average.to_string(),
                ),
                (
                    format!("traefik.http.middlewares.{name}.ratelimit.burst"),
                    burst.to_string(),
                ),
            ],

            Middleware::IpAllowList { name, source_ranges } => vec![(
                format!("traefik.http.middlewares.{name}.ipallowlist.sourcerange"),
                source_ranges.join(","),
            )],

            Middleware::Custom { .. } => vec![],
        }
    }

    /// The definition for the file provider, where the middleware is declared by name instead of
    /// by label. `None` for references to middlewares defined elsewhere.
    pub fn file_definition(&self) -> Option<serde_json::Value> {
        use serde_json::json;
        Some(match self {
            Middleware::StripPrefix { prefixes, .. } => json!({ "stripPrefix": { "prefixes": prefixes } }),
            Middleware::AddPrefix { prefix, .. } => json!({ "addPrefix": { "prefix": prefix } }),
            Middleware::RedirectScheme { scheme, permanent, .. } => {
                let mut redirect = json!({ "scheme": scheme.as_str() });
                if *permanent {
                    redirect["permanent"] = json!(true);
                }
                json!({ "redirectScheme": redirect })
            }
            Middleware::RedirectRegex {
                regex,
                replacement,
                permanent,
                ..
            } => json!({ "redirectRegex": {
                "regex": regex,
                "replacement": replacement,
                "permanent": permanent,
            } }),
            Middleware::BasicAuth { users, .. } => {
                let users: Vec<String> = users.iter().map(|(user, hash)| format!("{user}:{hash}")).collect();
                json!({ "basicAuth": { "users": users } })
            }
            Middleware::Compress { .. } => json!({ "compress": {} }),
            Middleware::RequestHeaders { headers, .. } => {
                json!({ "headers": { "customRequestHeaders": headers.iter().cloned().collect::<std::collections::BTreeMap<_, _>>() } })
            }
            Middleware::ResponseHeaders { headers, .. } => {
                json!({ "headers": { "customResponseHeaders": headers.iter().cloned().collect::<std::collections::BTreeMap<_, _>>() } })
            }
            Middleware::RateLimit { average, burst, .. } => {
                json!({ "rateLimit": { "average": average, "burst": burst } })
            }
            Middleware::IpAllowList { source_ranges, .. } => json!({ "ipAllowList": { "sourceRange": source_ranges } }),
            Middleware::Custom { .. } => return None,
        })
    }

    pub fn reference(&self) -> String {
        match self {
            Middleware::StripPrefix { name, .. } => name.clone(),
            Middleware::AddPrefix { name, .. } => name.clone(),
            Middleware::RedirectScheme { name, .. } => name.clone(),
            Middleware::RedirectRegex { name, .. } => name.clone(),
            Middleware::BasicAuth { name, .. } => name.clone(),
            Middleware::Compress { name } => name.clone(),
            Middleware::RequestHeaders { name, .. } => name.clone(),
            Middleware::ResponseHeaders { name, .. } => name.clone(),
            Middleware::RateLimit { name, .. } => name.clone(),
            Middleware::IpAllowList { name, .. } => name.clone(),
            Middleware::Custom { name } => name.clone(),
        }
    }
}

#[cfg(test)]
#[path = "middleware_test.rs"]
mod tests;
