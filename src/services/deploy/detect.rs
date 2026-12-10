//! Guesses an application's framework preset from the manifest files at the top of its project.
//! The ids match the presets offered in the build settings.

/// Files that say what a project is built with; only these are read out of an uploaded archive.
pub const MANIFESTS: &[&str] = &[
    "Dockerfile",
    "package.json",
    "Cargo.toml",
    "go.mod",
    "requirements.txt",
    "pyproject.toml",
    "composer.json",
    "Gemfile",
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
    "index.html",
];

/// The framework preset id for a project whose manifests are `(file name, content)` pairs.
pub fn detect_framework(manifests: &[(String, String)]) -> Option<&'static str> {
    let content = |name: &str| {
        manifests
            .iter()
            .find(|(file, _)| file == name)
            .map(|(_, content)| content.as_str())
    };
    let has = |name: &str| content(name).is_some();

    if has("Dockerfile") {
        return Some("dockerfile");
    }
    if let Some(package) = content("package.json") {
        return Some(javascript(package));
    }
    if has("Cargo.toml") {
        return Some("rust");
    }
    if has("go.mod") {
        return Some("go");
    }
    if let Some(composer) = content("composer.json") {
        return Some(if composer.contains("laravel/framework") {
            "laravel"
        } else {
            "php"
        });
    }
    if let Some(gemfile) = content("Gemfile") {
        return gemfile.contains("rails").then_some("rails");
    }
    let python = [content("requirements.txt"), content("pyproject.toml")];
    let python = python.iter().flatten().map(|text| text.to_ascii_lowercase());
    for text in python {
        if text.contains("django") {
            return Some("django");
        }
        if text.contains("fastapi") {
            return Some("fastapi");
        }
    }
    if ["pom.xml", "build.gradle", "build.gradle.kts"]
        .iter()
        .filter_map(|name| content(name))
        .any(|text| text.contains("spring"))
    {
        return Some("spring");
    }
    has("index.html").then_some("static")
}

fn javascript(package: &str) -> &'static str {
    let Ok(serde_json::Value::Object(package)) = serde_json::from_str(package) else {
        return "node";
    };
    let depends_on = |name: &str| {
        ["dependencies", "devDependencies"]
            .iter()
            .any(|section| package.get(*section).and_then(|deps| deps.get(name)).is_some())
    };
    if depends_on("next") {
        "nextjs"
    } else if depends_on("nuxt") {
        "nuxt"
    } else if depends_on("astro") {
        "astro"
    } else if depends_on("vite") {
        "vite"
    } else if depends_on("bun-types") || depends_on("@types/bun") {
        "bun"
    } else {
        "node"
    }
}
