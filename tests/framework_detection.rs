use app::services::deploy::archive;
use app::services::deploy::detect::detect_framework;

fn detected(files: &[(&str, &str)]) -> Option<&'static str> {
    let manifests: Vec<(String, String)> = files
        .iter()
        .map(|(name, content)| (name.to_string(), content.to_string()))
        .collect();
    detect_framework(&manifests)
}

fn tar(files: &[(&str, &str)]) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, content) in files {
        let mut block = [0u8; 512];
        block[..name.len()].copy_from_slice(name.as_bytes());
        block[100..107].copy_from_slice(b"0000644");
        block[124..135].copy_from_slice(format!("{:011o}", content.len()).as_bytes());
        block[156] = b'0';
        block[257..263].copy_from_slice(b"ustar\0");
        out.extend_from_slice(&block);
        let mut data = vec![0u8; content.len().div_ceil(512) * 512];
        data[..content.len()].copy_from_slice(content.as_bytes());
        out.extend_from_slice(&data);
    }
    out.extend_from_slice(&[0u8; 1024]);
    out
}

#[test]
fn javascript_projects_are_told_apart_by_their_dependencies() {
    let package = |deps: &str| format!(r#"{{"dependencies":{{{deps}}}}}"#);
    assert_eq!(
        detected(&[("package.json", &package(r#""next":"15""#))]),
        Some("nextjs")
    );
    assert_eq!(detected(&[("package.json", &package(r#""nuxt":"3""#))]), Some("nuxt"));
    assert_eq!(detected(&[("package.json", &package(r#""astro":"5""#))]), Some("astro"));
    assert_eq!(
        detected(&[("package.json", r#"{"devDependencies":{"vite":"6"}}"#)]),
        Some("vite")
    );
    assert_eq!(
        detected(&[("package.json", &package(r#""express":"4""#))]),
        Some("node")
    );
    assert_eq!(detected(&[("package.json", "not json")]), Some("node"));
}

#[test]
fn other_languages_are_detected_from_their_manifests() {
    assert_eq!(detected(&[("Cargo.toml", "[package]")]), Some("rust"));
    assert_eq!(detected(&[("go.mod", "module x")]), Some("go"));
    assert_eq!(
        detected(&[("composer.json", r#"{"require":{"laravel/framework":"^12"}}"#)]),
        Some("laravel")
    );
    assert_eq!(detected(&[("composer.json", "{}")]), Some("php"));
    assert_eq!(detected(&[("Gemfile", "gem 'rails'")]), Some("rails"));
    assert_eq!(detected(&[("requirements.txt", "Django==5\n")]), Some("django"));
    assert_eq!(
        detected(&[("pyproject.toml", "dependencies = [\"fastapi\"]")]),
        Some("fastapi")
    );
    assert_eq!(
        detected(&[("pom.xml", "<artifactId>spring-boot</artifactId>")]),
        Some("spring")
    );
    assert_eq!(detected(&[("index.html", "<html>")]), Some("static"));
    assert_eq!(detected(&[]), None);
}

#[test]
fn a_dockerfile_wins_over_other_manifests() {
    assert_eq!(
        detected(&[
            ("package.json", r#"{"dependencies":{"next":"15"}}"#),
            ("Dockerfile", "FROM node")
        ]),
        Some("dockerfile")
    );
}

#[test]
fn an_uploaded_archive_reports_the_framework_of_its_project() {
    let nested = tar(&[
        ("app/package.json", r#"{"dependencies":{"next":"15"}}"#),
        ("app/src/package.json", r#"{"dependencies":{"astro":"5"}}"#),
    ]);
    let found = archive::inspect(&nested).unwrap();
    assert_eq!(found.root.as_deref(), Some("app"));
    assert_eq!(found.framework, Some("nextjs"));

    let flat = tar(&[("go.mod", "module x"), ("main.go", "package main")]);
    assert_eq!(archive::inspect(&flat).unwrap().framework, Some("go"));

    let unknown = tar(&[("notes.txt", "hello")]);
    assert_eq!(archive::inspect(&unknown).unwrap().framework, None);
}

fn runtime(files: &[(&str, &str)]) -> Option<&'static str> {
    let manifests: Vec<(String, String)> = files
        .iter()
        .map(|(name, content)| (name.to_string(), content.to_string()))
        .collect();
    app::services::deploy::detect::detect_runtime(&manifests)
}

#[test]
fn runtime_names_the_framework_before_the_language() {
    let package = |deps: &str| format!(r#"{{"dependencies":{{{deps}}}}}"#);
    for (dep, expected) in [
        ("next", "nextjs"),
        ("@sveltejs/kit", "svelte"),
        ("@nestjs/core", "nestjs"),
        ("hono", "hono"),
        ("express", "express"),
        ("fastify", "fastify"),
    ] {
        let json = package(&format!(r#""{dep}":"1""#));
        assert_eq!(runtime(&[("package.json", &json)]), Some(expected));
    }
    assert_eq!(
        runtime(&[("package.json", &package(r#""left-pad":"1""#))]),
        Some("nodejs")
    );
    assert_eq!(
        runtime(&[("package.json", "{}"), ("tsconfig.json", "{}")]),
        Some("typescript")
    );
    assert_eq!(runtime(&[("deno.json", "{}")]), Some("deno"));
}

#[test]
fn runtime_reads_go_rust_python_php_ruby_and_jvm_manifests() {
    assert_eq!(
        runtime(&[("go.mod", "require github.com/gofiber/fiber/v2 v2")]),
        Some("fiber")
    );
    assert_eq!(
        runtime(&[("go.mod", "require github.com/gin-gonic/gin v1")]),
        Some("gin")
    );
    assert_eq!(runtime(&[("go.mod", "module x")]), Some("go"));
    assert_eq!(
        runtime(&[("Cargo.toml", "[dependencies]\naxum = \"0.8\"")]),
        Some("axum")
    );
    assert_eq!(runtime(&[("Cargo.toml", "[package]")]), Some("rust"));
    assert_eq!(runtime(&[("requirements.txt", "Flask==3")]), Some("flask"));
    assert_eq!(
        runtime(&[("pyproject.toml", "dependencies=['fastapi']")]),
        Some("fastapi")
    );
    assert_eq!(runtime(&[("requirements.txt", "requests")]), Some("python"));
    assert_eq!(
        runtime(&[("composer.json", r#"{"require":{"symfony/console":"7"}}"#)]),
        Some("symfony")
    );
    assert_eq!(runtime(&[("composer.json", "{}")]), Some("php"));
    assert_eq!(runtime(&[("Gemfile", "gem 'sinatra'")]), Some("sinatra"));
    assert_eq!(runtime(&[("Gemfile", "gem 'rake'")]), Some("ruby"));
    assert_eq!(runtime(&[("pom.xml", "spring-boot")]), Some("spring"));
    assert_eq!(runtime(&[("build.gradle.kts", "kotlin(\"jvm\")")]), Some("kotlin"));
    assert_eq!(runtime(&[("mix.exs", "{:phoenix, \"~> 1.7\"}")]), Some("phoenix"));
}

#[test]
fn runtime_falls_back_to_dockerfile_then_static() {
    assert_eq!(runtime(&[("Dockerfile", "FROM scratch")]), Some("docker"));
    assert_eq!(
        runtime(&[("Dockerfile", "FROM golang"), ("go.mod", "module x")]),
        Some("go")
    );
    assert_eq!(runtime(&[("index.html", "<html>")]), Some("static"));
    assert_eq!(runtime(&[]), None);
}
