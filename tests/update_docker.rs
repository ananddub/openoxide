//! A Docker-mode update with real Docker Compose, in a throwaway project of stand-in images that
//! boot, migrate and health-check like the panel does. Run with `--ignored`; it removes the project,
//! its images and the tags it created.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use app::services::update::docker::DockerHost;
use app::services::update::runner;
use app::services::update::{Phase, Run, Store};
use os::docker::DockerCli;

const PANEL: &str = r#"#!/bin/sh
version=$(cat /version)
if [ "$1" = migrate ]; then
    echo "migrated-by-$version" >> /app/storage/database.sqlite
    [ ! -f /broken-migration ]
    exit
fi
[ ! -f /broken-boot ] || exit 1
printf '{"version":"%s","started_at":%s}' "$version" "$(date +%s)" > /app/storage/app/updates/running.json
touch /tmp/ready
exec sleep 3600
"#;

fn docker(args: &[&str]) -> String {
    let output = Command::new("docker").args(args).output().expect("docker CLI");
    assert!(
        output.status.success(),
        "docker {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn current_user() -> String {
    let id = |flag| {
        let output = Command::new("id").arg(flag).output().unwrap();
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    };
    format!("{}:{}", id("-u"), id("-g"))
}

struct Project {
    dir: tempfile::TempDir,
    name: String,
    images: Vec<String>,
    from: String,
    to: String,
}

impl Project {
    /// A running v1 panel. `scenario` keeps the parallel tests' tags apart.
    fn start(scenario: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let name = format!("oxupdate-{scenario}-{}", std::process::id());
        let mut project = Self {
            dir,
            images: Vec::new(),
            from: format!("v1.0.0-{name}"),
            to: format!("v1.1.0-{name}"),
            name,
        };
        let image = project.build(&project.from.clone(), None);
        let root = project.dir.path();
        std::fs::create_dir_all(root.join("storage/app/updates")).unwrap();
        std::fs::write(root.join("storage/database.sqlite"), "accounts\n").unwrap();
        std::fs::write(root.join(".env"), "# operator settings\nKEEP=me\n").unwrap();
        let compose = format!(
            "services:\n  panel:\n    image: ${{OPENOXIDE_IMAGE:-{image}}}\n    init: true\n    \
             restart: unless-stopped\n    user: \"{}\"\n    volumes:\n      - ./storage:/app/storage\n    \
             healthcheck:\n      test: [CMD, test, -f, /tmp/ready]\n      interval: 1s\n      retries: 5\n",
            current_user()
        );
        std::fs::write(root.join("compose.yml"), compose).unwrap();
        project.compose(&["up", "--detach", "--wait"]);
        project
    }

    fn build(&mut self, version: &str, broken: Option<&str>) -> String {
        let context = self.dir.path().join(format!("image-{version}"));
        std::fs::create_dir_all(&context).unwrap();
        std::fs::write(context.join("panel"), PANEL).unwrap();
        std::fs::write(context.join("version"), version).unwrap();
        let flag = broken.map(|flag| format!("RUN touch /{flag}\n")).unwrap_or_default();
        std::fs::write(
            context.join("Dockerfile"),
            format!("FROM alpine:latest\nCOPY version /version\nCOPY --chmod=755 panel /panel\n{flag}ENTRYPOINT [\"/panel\"]\n"),
        )
        .unwrap();
        let tag = format!("{}-image:{version}", self.name);
        docker(&["build", "-q", "-t", &tag, context.to_str().unwrap()]);
        self.images.push(tag.clone());
        docker(&["image", "inspect", "--format", "{{.Id}}", &tag])
    }

    fn file(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn compose(&self, args: &[&str]) -> String {
        let file = self.file("compose.yml");
        let mut all = vec!["compose", "-f", file.to_str().unwrap(), "-p", &self.name];
        all.extend(args);
        docker(&all)
    }

    fn running_image(&self) -> String {
        let container = self.compose(&["ps", "-q", "panel"]);
        docker(&["container", "inspect", "--format", "{{.Image}}", &container])
    }

    fn database(&self) -> String {
        std::fs::read_to_string(self.file("storage/database.sqlite")).unwrap()
    }

    /// Runs the update to `image` and returns how it ended.
    async fn update_to(&self, image: String) -> Run {
        let store = Store::new(self.file("storage/app/updates"));
        let mut run = Run::new(&self.from, &self.to, "admin@example.com");
        store.begin(&run).unwrap();
        let host = DockerHost {
            docker: DockerCli::new_local(),
            store: store.clone(),
            run_dir: store.run_dir(&run.id),
            compose_files: vec![self.file("compose.yml").to_string_lossy().into_owned()],
            project: self.name.clone(),
            env_file: self.file(".env"),
            database: self.file("storage/database.sqlite"),
            image,
            current_image: self.running_image(),
            from_version: self.from.clone(),
            to_version: self.to.clone(),
            health_timeout: Duration::from_secs(60),
        };
        runner::run(&store, &host, &mut run).await.unwrap();
        assert!(!store.is_held());
        run
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let file = self.file("compose.yml");
        let down = [
            "compose",
            "-f",
            file.to_str().unwrap_or_default(),
            "-p",
            &self.name,
            "down",
            "--volumes",
        ];
        let _ = Command::new("docker").args(down).output();
        let managed = [
            format!("openoxide-managed:{}", self.to),
            format!("openoxide-managed:rollback-{}", self.from),
        ];
        let _ = Command::new("docker")
            .args(["image", "rm", "-f"])
            .args(managed.iter().chain(&self.images))
            .output();
    }
}

fn env_file(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

#[tokio::test]
#[ignore = "needs Docker; run with --ignored"]
async fn compose_is_recreated_on_the_new_image_and_keeps_its_settings() {
    let mut project = Project::start("ok");
    let next = project.build(&project.to.clone(), None);

    let run = project.update_to(next.clone()).await;

    assert_eq!(run.phase, Phase::Completed, "{:?}", run.log);
    assert_eq!(project.running_image(), next);
    assert_eq!(project.database(), format!("accounts\nmigrated-by-{}\n", project.to));
    assert_eq!(
        env_file(&project.file(".env")),
        format!(
            "# operator settings\nKEEP=me\nOPENOXIDE_IMAGE=openoxide-managed:{}\n",
            project.to
        )
    );
}

#[tokio::test]
#[ignore = "needs Docker; run with --ignored"]
async fn a_failed_migration_restores_the_database_and_previous_image() {
    let mut project = Project::start("migration");
    let previous = project.running_image();
    let broken = project.build(&project.to.clone(), Some("broken-migration"));

    let run = project.update_to(broken).await;

    assert_eq!(run.phase, Phase::RolledBack, "{:?}", run.log);
    assert!(run.error.as_deref().unwrap().contains("Migration failed"));
    assert_eq!(project.running_image(), previous);
    assert_eq!(project.database(), "accounts\n");
}

#[tokio::test]
#[ignore = "needs Docker; run with --ignored"]
async fn a_crash_looping_image_is_rolled_back() {
    let mut project = Project::start("boot");
    let previous = project.running_image();
    let broken = project.build(&project.to.clone(), Some("broken-boot"));

    let run = project.update_to(broken).await;

    assert_eq!(run.phase, Phase::RolledBack, "{:?}", run.log);
    assert_eq!(project.running_image(), previous);
    assert_eq!(project.database(), "accounts\n");
    assert!(env_file(&project.file(".env")).contains("KEEP=me"));
}
