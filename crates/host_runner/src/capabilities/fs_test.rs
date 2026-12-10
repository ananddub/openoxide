use super::*;

fn policy(root: &Path) -> Policy {
    Policy {
        fs_roots: vec![root.to_path_buf()],
        ..Default::default()
    }
}

#[test]
fn write_read_list_stay_inside_the_root() {
    let dir = tempfile::tempdir().unwrap();
    let p = policy(dir.path());
    let file = dir.path().join("a.txt");
    let path = file.display().to_string();
    let w = |path: &str| {
        atomic_write(
            &p,
            &WriteRequest {
                path: path.into(),
                content: "hi".into(),
                mode: Some(0o600),
            },
        )
    };
    assert_eq!(w(&path), Ok(2));
    assert_eq!(read(&p, &PathRequest { path: path.clone() }).unwrap(), b"hi");
    let listing = list(
        &p,
        &PathRequest {
            path: dir.path().display().to_string(),
        },
    )
    .unwrap();
    assert!(String::from_utf8(listing).unwrap().contains("a.txt"));
    // No temp files survive a successful write.
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);

    assert!(w("/etc/oxide-test").is_err());
    assert!(w(&format!("{}/../x", dir.path().display())).is_err());
    assert!(w("relative").is_err());
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("s"), "secret").unwrap();
    std::os::unix::fs::symlink(outside.path(), dir.path().join("link")).unwrap();
    assert!(
        read(
            &p,
            &PathRequest {
                path: format!("{}/link/s", dir.path().display())
            }
        )
        .is_err()
    );
    assert!(w(&format!("{}/link/new", dir.path().display())).is_err());
}
