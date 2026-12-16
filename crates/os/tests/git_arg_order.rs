use oxos::git::GitCli;

#[test]
fn fetch_emits_options_before_remote_and_refspec() {
    let git = GitCli::new_local();
    let argv = git
        .fetch()
        .end_of_options()
        .remote("https://example.com/app.git")
        .refspec("main")
        .depth(1)
        .progress()
        .argv();
    assert_eq!(
        argv,
        [
            "fetch",
            "--depth",
            "1",
            "--progress",
            "--",
            "https://example.com/app.git",
            "main"
        ]
    );
}

#[test]
fn clone_emits_options_before_url_and_destination() {
    let git = GitCli::new_local();
    let argv = git
        .clone("https://example.com/app.git")
        .end_of_options()
        .destination("/srv/app")
        .branch("main")
        .progress()
        .argv();
    assert_eq!(
        argv,
        [
            "clone",
            "--branch",
            "main",
            "--progress",
            "--",
            "https://example.com/app.git",
            "/srv/app"
        ]
    );
}

fn git_in(dir: &std::path::Path, args: &[&str]) {
    let status = std::process::Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "-c",
            "protocol.file.allow=always",
        ])
        .args(args)
        .current_dir(dir)
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?} failed");
}

#[tokio::test]
async fn real_git_accepts_progress_clone_and_fetch_against_a_bare_repo() {
    let root = tempfile::tempdir().unwrap();
    let bare = root.path().join("origin.git");
    let seed = root.path().join("seed");
    let work = root.path().join("work");
    std::fs::create_dir_all(&seed).unwrap();
    git_in(root.path(), &["init", "--bare", "-b", "main", bare.to_str().unwrap()]);
    git_in(&seed, &["init", "-b", "main"]);
    std::fs::write(seed.join("a.txt"), "one").unwrap();
    git_in(&seed, &["add", "."]);
    git_in(&seed, &["commit", "-m", "one"]);
    git_in(&seed, &["push", bare.to_str().unwrap(), "main"]);

    let url = format!("file://{}", bare.display());
    let git = GitCli::new_local();
    git.clone(&url)
        .end_of_options()
        .destination(work.to_str().unwrap())
        .branch("main")
        .depth(1)
        .progress()
        .run()
        .await
        .unwrap();
    assert!(work.join("a.txt").exists());

    std::fs::write(seed.join("b.txt"), "two").unwrap();
    git_in(&seed, &["add", "."]);
    git_in(&seed, &["commit", "-m", "two"]);
    git_in(&seed, &["push", bare.to_str().unwrap(), "main"]);

    git.with_repository(work.to_str().unwrap())
        .fetch()
        .end_of_options()
        .remote(&url)
        .refspec("main")
        .depth(1)
        .progress()
        .run()
        .await
        .unwrap();
}
