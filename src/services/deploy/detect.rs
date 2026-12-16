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
    "mix.exs",
    "deno.json",
    "deno.jsonc",
    "bun.lock",
    "bun.lockb",
    "tsconfig.json",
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

/// The specific framework or language a service is written in, as stored in `services.runtime`.
/// A language manifest wins over a Dockerfile, which only names the runtime when nothing else does.
pub fn detect_runtime(manifests: &[(String, String)]) -> Option<&'static str> {
    let content = |name: &str| {
        manifests
            .iter()
            .find(|(file, _)| file == name)
            .map(|(_, content)| content.to_ascii_lowercase())
    };
    let has = |name: &str| manifests.iter().any(|(file, _)| file == name);
    let any_has = |names: &[&str], needle: &str| {
        names
            .iter()
            .filter_map(|name| content(name))
            .any(|text| text.contains(needle))
    };
    let first = |names: &[&str], table: &[(&'static str, &'static str)]| {
        let texts: Vec<String> = names.iter().filter_map(|name| content(name)).collect();
        table
            .iter()
            .find(|(needle, _)| texts.iter().any(|text| text.contains(needle)))
            .map(|(_, runtime)| *runtime)
    };

    if let Some(package) = content("package.json") {
        return Some(javascript_runtime(&package, has("tsconfig.json")));
    }
    if has("deno.json") || has("deno.jsonc") {
        return Some("deno");
    }
    if has("Cargo.toml") {
        let frameworks = [("axum", "axum"), ("actix-web", "actix"), ("rocket", "rocket")];
        return Some(first(&["Cargo.toml"], &frameworks).unwrap_or("rust"));
    }
    if has("go.mod") {
        let frameworks = [
            ("gofiber/fiber", "fiber"),
            ("gin-gonic/gin", "gin"),
            ("labstack/echo", "echo"),
        ];
        return Some(first(&["go.mod"], &frameworks).unwrap_or("go"));
    }
    if has("composer.json") {
        let frameworks = [("laravel/framework", "laravel"), ("symfony/", "symfony")];
        return Some(first(&["composer.json"], &frameworks).unwrap_or("php"));
    }
    if has("Gemfile") {
        return Some(first(&["Gemfile"], &[("rails", "rails"), ("sinatra", "sinatra")]).unwrap_or("ruby"));
    }
    let python = ["requirements.txt", "pyproject.toml"];
    if python.iter().any(|name| has(name)) {
        let frameworks = [("fastapi", "fastapi"), ("django", "django"), ("flask", "flask")];
        return Some(first(&python, &frameworks).unwrap_or("python"));
    }
    let jvm = ["pom.xml", "build.gradle", "build.gradle.kts"];
    if jvm.iter().any(|name| has(name)) {
        if any_has(&jvm, "spring") {
            return Some("spring");
        }
        return Some(if any_has(&jvm, "kotlin") { "kotlin" } else { "java" });
    }
    if has("mix.exs") {
        return Some(if any_has(&["mix.exs"], ":phoenix") {
            "phoenix"
        } else {
            "elixir"
        });
    }
    if has("Dockerfile") {
        return Some("docker");
    }
    has("index.html").then_some("static")
}

fn javascript_runtime(package: &str, typescript: bool) -> &'static str {
    let Ok(serde_json::Value::Object(package)) = serde_json::from_str::<serde_json::Value>(package) else {
        return "nodejs";
    };
    let depends_on = |name: &str| {
        ["dependencies", "devdependencies"]
            .iter()
            .any(|section| package.get(*section).and_then(|deps| deps.get(name)).is_some())
    };
    let frameworks = [
        ("next", "nextjs"),
        ("nuxt", "nuxt"),
        ("astro", "astro"),
        ("@sveltejs/kit", "svelte"),
        ("@nestjs/core", "nestjs"),
        ("hono", "hono"),
        ("express", "express"),
        ("fastify", "fastify"),
        ("vite", "vite"),
        ("bun-types", "bun"),
        ("@types/bun", "bun"),
    ];
    frameworks
        .iter()
        .find(|(name, _)| depends_on(name))
        .map_or(if typescript { "typescript" } else { "nodejs" }, |(_, runtime)| runtime)
}
