//! Property tests for the panel's pure logic: address filtering, route rendering, template
//! resolution, cron matching and status invariants.

use std::collections::HashMap;
use std::net::Ipv4Addr;

use app::console::is_due;
use app::models::{DeploymentStatus, Service, ServiceDomain, ServiceKind, User};
use app::services::public_ip::public_ipv4;
use app::services::routing::{self, valid_host};
use app::services::templates::{ResolveOptions, resolve_template_toml_with};
use laravel::model::create;
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::test_runner::{Config, TestCaseError, TestRunner};

fn is_public(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    let reserved = a == 0
        || a == 10
        || a == 127
        || (a == 100 && (64..=127).contains(&b))
        || (a == 198 && (18..=19).contains(&b))
        || (a == 169 && b == 254)
        || (a == 172 && (16..=31).contains(&b))
        || (a == 192 && b == 168)
        || a >= 224
        || ip.octets()[..3] == [192, 0, 2]
        || ip.octets()[..3] == [192, 0, 0]
        || ip.octets()[..3] == [198, 51, 100]
        || ip.octets()[..3] == [203, 0, 113];
    !reserved
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn private_loopback_linklocal_and_reserved_ipv4_are_rejected(
        b in 0u8..=255, c in 0u8..=255, d in 0u8..=255, second in 16u8..=31, cgnat in 64u8..=127, class in 224u8..=255,
    ) {
        for rejected in [
            format!("10.{b}.{c}.{d}"),
            format!("127.{b}.{c}.{d}"),
            format!("0.{b}.{c}.{d}"),
            format!("172.{second}.{c}.{d}"),
            format!("192.168.{c}.{d}"),
            format!("169.254.{c}.{d}"),
            format!("{class}.{b}.{c}.{d}"),
            format!("100.{cgnat}.{c}.{d}"),
        ] {
            prop_assert!(public_ipv4(&rejected).is_none(), "{rejected} must be rejected");
        }
    }

    #[test]
    fn public_ipv4_agrees_with_the_range_table_and_round_trips(octets in any::<[u8; 4]>(), pad in "[ \t]{0,3}") {
        let ip = Ipv4Addr::from(octets);
        let text = format!("{pad}{ip}{pad}");
        let parsed = public_ipv4(&text);
        if is_public(ip) {
            prop_assert_eq!(parsed, Some(ip));
        } else {
            prop_assert_eq!(parsed, None);
        }
    }

    #[test]
    fn arbitrary_text_never_panics_and_only_ipv4_literals_pass(text in ".{0,40}") {
        if let Some(ip) = public_ipv4(&text) {
            prop_assert_eq!(text.trim().parse::<Ipv4Addr>().ok(), Some(ip));
        }
    }

    #[test]
    fn hosts_with_injection_characters_are_invalid(
        prefix in "[a-z0-9.-]{0,10}", bad in prop::sample::select(vec!['`', '"', '\'', ' ', '|', '&', '(', ')', '\n', '/', ':', ';', '$', '\\', '{', '}']),
        suffix in "[a-z0-9.-]{0,10}",
    ) {
        let host = format!("{prefix}{bad}{suffix}");
        prop_assert!(!valid_host(&host));
    }

    #[test]
    fn plain_hostnames_are_valid(host in "[a-z0-9][a-z0-9._-]{0,30}") {
        prop_assert!(valid_host(&host));
    }

    #[test]
    fn template_resolution_never_panics_on_arbitrary_input(toml in ".{0,200}", ip in proptest::option::of("[0-9.]{0,15}")) {
        let options = ResolveOptions { server_ip: ip.as_deref(), ..Default::default() };
        let _ = resolve_template_toml_with(&toml, &options);
    }

    #[test]
    fn template_resolution_never_panics_on_structured_garbage(
        value in ".{0,60}", host in ".{0,60}", name in "[a-z]{0,8}",
    ) {
        let escape = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"").replace(['\n', '\r'], " ");
        let toml = format!(
            "[variables]\nv = \"{}\"\n[config]\nenv = [\"K=${{{}}}\"]\n[[config.domains]]\nserviceName = \"web\"\nport = 80\nhost = \"{}\"\n",
            escape(&value), escape(&name), escape(&host),
        );
        let _ = resolve_template_toml_with(&toml, &ResolveOptions::default());
    }

    #[test]
    fn valid_helpers_resolve_cleanly(len in 1usize..64, port in 1u16..65535, ip in any::<[u8; 4]>()) {
        let ip = Ipv4Addr::from(ip).to_string();
        let toml = format!(
            "[variables]\nmain = \"${{domain}}\"\npw = \"${{password:{len}}}\"\nkey = \"${{hex:{len}}}\"\n\
             [config]\nenv = [\"PASSWORD=${{pw}}\", \"HEX=${{key}}\", \"ID=${{uuid}}\", \"PROJECT=${{project_name}}\", \"ENV=${{environment}}\"]\n\
             [[config.domains]]\nserviceName = \"web\"\nport = {port}\nhost = \"${{main}}\"\n"
        );
        let options = ResolveOptions {
            server_ip: Some(&ip),
            project_name: Some("shop"),
            environment: Some("staging"),
            overrides: HashMap::new(),
        };
        let resolved = resolve_template_toml_with(&toml, &options).expect("a valid template resolves");
        prop_assert!(!resolved.env.contains("${"), "{}", resolved.env);
        prop_assert!(resolved.env.contains("PROJECT=shop") && resolved.env.contains("ENV=staging"));
        let password = resolved.env.lines().find_map(|l| l.strip_prefix("PASSWORD=")).unwrap();
        prop_assert_eq!(password.len(), len);
        let hex = resolved.env.lines().find_map(|l| l.strip_prefix("HEX=")).unwrap();
        prop_assert_eq!(hex.len(), len * 2);
        prop_assert!(hex.chars().all(|c| c.is_ascii_hexdigit()));
        let [domain] = &resolved.domains[..] else { panic!("one domain") };
        prop_assert_eq!(domain.port, i64::from(port));
        prop_assert!(domain.host.ends_with(".sslip.io"), "{}", domain.host);
        prop_assert!(domain.host.contains(&ip.replace('.', "-")));
        prop_assert!(valid_host(&domain.host));
    }

    #[test]
    fn user_overrides_win_over_template_variables(value in "[A-Za-z0-9]{1,20}") {
        let toml = "[variables]\nname = \"default\"\n[config]\nenv = [\"NAME=${name}\"]\n";
        let options = ResolveOptions {
            overrides: HashMap::from([("name".to_string(), value.clone())]),
            ..Default::default()
        };
        let resolved = resolve_template_toml_with(toml, &options).unwrap();
        prop_assert_eq!(resolved.env, format!("NAME={value}"));
    }

    #[test]
    fn a_wildcard_schedule_is_due_every_minute(at in 0i64..4_000_000_000) {
        prop_assert!(is_due("* * * * *", at));
    }

    #[test]
    fn step_schedules_fire_exactly_on_their_minutes(at in 0i64..4_000_000_000, step in 1i64..=30) {
        let minute = at.div_euclid(60) % 60;
        prop_assert_eq!(is_due(&format!("*/{step} * * * *"), at), minute % step == 0);
    }

    #[test]
    fn matching_ignores_the_seconds_within_a_minute(at in 0i64..4_000_000_000, minute in 0u8..60, hour in 0u8..24) {
        let expression = format!("{minute} {hour} * * *");
        let start = at - at.rem_euclid(60);
        prop_assert_eq!(is_due(&expression, start), is_due(&expression, start + 59));
    }

    #[test]
    fn a_daily_schedule_always_comes_due_within_a_day(at in 0i64..4_000_000_000, minute in 0u8..60, hour in 0u8..24) {
        let expression = format!("{minute} {hour} * * *");
        let start = at - at.rem_euclid(60);
        let next = (0..=1440i64).map(|n| start + n * 60).find(|t| is_due(&expression, *t));
        let next = next.expect("a daily schedule fires within 24h");
        prop_assert!(next >= start && next - start <= 1440 * 60);
        // …and then not again for the next 23h59m.
        prop_assert!(!((next + 60)..(next + 1440 * 60)).step_by(60).any(|t| is_due(&expression, t)));
    }

    #[test]
    fn malformed_expressions_are_never_due_and_never_panic(expression in ".{0,40}", at in any::<i64>()) {
        let _ = is_due(&expression, at);
        if expression.split_whitespace().count() != 5 {
            prop_assert!(!is_due(&expression, at));
        }
    }
}

#[test]
fn every_deployment_status_is_active_or_finished_never_both() {
    use DeploymentStatus::*;
    let all = [Queued, Running, Succeeded, Failed, Cancelled];
    for status in all {
        assert_ne!(
            DeploymentStatus::ACTIVE.contains(&status),
            status.is_finished(),
            "{status:?}"
        );
    }
    // Only queued and running deployments block the next one; every terminal state releases it.
    assert_eq!(all.iter().filter(|s| s.is_finished()).count(), 3);
    for status in all {
        let json = serde_json::to_string(&status).unwrap();
        assert_eq!(serde_json::from_str::<DeploymentStatus>(&json).unwrap(), status);
    }
}

/// Traefik rendering needs a persisted domain to start from; the properties then mutate clones of it.
#[laravel::test]
async fn rendered_routes_are_parseable_yaml_with_one_router_per_domain(_app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Prop",
        email: "prop@example.com",
        password: "password123",
    })
    .await?;
    let project = create!(app::models::Project {
        user_id: user.id,
        name: "prop",
        slug: "prop",
        description: None::<String>,
    })
    .await?;
    let service = create!(Service {
        project_id: project.id,
        name: "web",
        kind: ServiceKind::App,
        branch: "main",
        port: 3000,
    })
    .await?;
    let base = create!(ServiceDomain {
        service_id: service.id,
        host: "example.com",
        path: "/",
        port: 8080,
    })
    .await?;

    let host = prop_oneof![
        "[a-z0-9][a-z0-9-]{0,20}(\\.[a-z0-9-]{1,10}){0,3}",
        ".{0,20}",
        "[a-z]{1,5}[`\"' |&()$;{}\\\\][a-z]{0,5}",
    ];
    let path = prop_oneof!["/[a-z0-9/_-]{0,15}", ".{0,15}"];
    let strategy = (
        prop::collection::vec((host, path, 1i32..65535, any::<bool>(), any::<bool>()), 0..6),
        any::<bool>(),
    );

    let mut runner = TestRunner::new(Config::with_cases(300));
    runner
        .run(&strategy, |(rows, _)| {
            let domains: Vec<ServiceDomain> = rows
                .iter()
                .enumerate()
                .map(|(index, (host, path, port, https, strip))| {
                    let mut domain = base.clone();
                    domain.id = index as u64 + 1;
                    domain.host = host.clone();
                    domain.path = path.clone();
                    domain.port = *port;
                    domain.https = *https;
                    domain.strip_path = *strip;
                    domain
                })
                .collect();
            let routes: Vec<(&ServiceDomain, String)> = domains.iter().map(|d| (d, "web".to_string())).collect();
            let rendered = routing::render(service.id, &routes, &Default::default());

            // Ids are unique here, so each renderable domain contributes exactly one `web` or
            // `websecure` router, plus one redirect router when it terminates TLS.
            let renderable: Vec<&ServiceDomain> = domains
                .iter()
                .filter(|d| {
                    valid_host(&d.host) && {
                        let p = d.path.trim();
                        p.is_empty()
                            || (p.starts_with('/') && !p.contains(['`', '"', '\'']) && !p.contains(char::is_whitespace))
                    }
                })
                .collect();
            let Some(yaml) = rendered else {
                prop_assert!(renderable.is_empty(), "renderable domains produced nothing");
                return Ok(());
            };
            prop_assert!(!renderable.is_empty());
            let parsed: serde_yaml_ng::Value =
                serde_yaml_ng::from_str(&yaml).map_err(|e| TestCaseError::fail(format!("{e}: {yaml}")))?;
            let routers = parsed["http"]["routers"]
                .as_mapping()
                .ok_or_else(|| TestCaseError::fail("no routers"))?;
            let main_routers = routers
                .iter()
                .filter(|(name, _)| !name.as_str().unwrap().ends_with("-https"))
                .count();
            prop_assert_eq!(main_routers, renderable.len());
            let redirects = routers
                .iter()
                .filter(|(name, _)| name.as_str().unwrap().ends_with("-https"))
                .count();
            prop_assert_eq!(redirects, renderable.iter().filter(|d| d.https).count());
            for (_, router) in routers {
                let rule = router["rule"].as_str().unwrap();
                prop_assert!(rule.starts_with("Host(`"), "{rule}");
                prop_assert_eq!(rule.matches('`').count() % 2, 0);
            }
            Ok(())
        })
        .map_err(|e| laravel::Error::msg(e.to_string()))?;
    Ok(())
}
