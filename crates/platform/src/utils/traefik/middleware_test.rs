use super::Middleware;

#[test]
fn application_middlewares_render_typed_labels() {
    let cases = [
        Middleware::RedirectRegex {
            name: "redirect".into(),
            regex: "^http://old/(.*)".into(),
            replacement: "https://new/$1".into(),
            permanent: true,
        },
        Middleware::BasicAuth {
            name: "auth".into(),
            users: vec![("admin".into(), "$2b$12$hash".into())],
        },
        Middleware::RateLimit {
            name: "limit".into(),
            average: 100,
            burst: 20,
        },
        Middleware::IpAllowList {
            name: "allow".into(),
            source_ranges: vec!["10.0.0.0/8".into()],
        },
    ];
    let labels = cases
        .into_iter()
        .flat_map(|middleware| middleware.labels())
        .collect::<std::collections::BTreeMap<_, _>>();

    assert_eq!(
        labels["traefik.http.middlewares.redirect.redirectregex.permanent"],
        "true"
    );
    assert_eq!(
        labels["traefik.http.middlewares.auth.basicauth.users"],
        "admin:$$2b$$12$$hash"
    );
    assert_eq!(labels["traefik.http.middlewares.limit.ratelimit.average"], "100");
    assert_eq!(
        labels["traefik.http.middlewares.allow.ipallowlist.sourcerange"],
        "10.0.0.0/8"
    );
}

#[test]
fn request_and_response_headers_are_distinct() {
    let request = Middleware::RequestHeaders {
        name: "request".into(),
        headers: vec![("X-Request".into(), "one".into())],
    };
    let response = Middleware::ResponseHeaders {
        name: "response".into(),
        headers: vec![("X-Response".into(), "two".into())],
    };

    assert!(request.labels()[0].0.contains("customrequestheaders"));
    assert!(response.labels()[0].0.contains("customresponseheaders"));
}
