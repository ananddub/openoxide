use super::*;

fn base() -> RsyncBuilder {
    RsyncBuilder::new()
        .archive()
        .preserve_metadata()
        .resumable()
        .progress()
        .ssh(RsyncSsh {
            port: 22,
            identity_file: "/tmp/mig_key".into(),
            known_hosts_file: "/tmp/mig_known_hosts".into(),
        })
        .source("/var/lib/docker/volumes/app-data/_data/")
        .destination("root@10.0.0.5:/opt/openoxide/migrations/7/staging/volume:abcd/")
}

#[test]
fn builds_expected_argv() {
    let args = base().build_args().expect("argv");
    assert_eq!(args[0], "-a");
    assert_eq!(args[1], "-HAX");
    assert!(args.iter().any(|i| i == "--partial"));
    assert!(args.iter().any(|i| i == "--append-verify"));
    assert!(args.iter().any(|i| i == "--info=progress2"));
    let e = args.iter().position(|x| x == "-e").unwrap();
    assert!(args[e + 1].starts_with("ssh -p 22 -i /tmp/mig_key"));
    assert!(args[e + 1].contains("-o UserKnownHostsFile=/tmp/mig_known_hosts"));
    assert!(args[e + 1].contains("StrictHostKeyChecking=yes"));
    assert!(args[e + 1].contains("BatchMode=yes"));
}

#[test]
fn separator_precedes_paths() {
    let args = base().build_args().unwrap();
    let dd = args.iter().position(|x| x == "--").unwrap();
    assert_eq!(args[dd + 1], "/var/lib/docker/volumes/app-data/_data/");
    assert!(args[dd + 2].starts_with("root@10.0.0.5:"));
}

#[test]
fn metacharacters_in_paths_stay_single_argv_tokens() {
    // Gate G2 analog: these never reach a shell, so they must survive as
    // exactly one argument each, byte-for-byte.
    let args = RsyncBuilder::new()
        .archive()
        .source("/tmp/$(touch /tmp/pwned); x/")
        .destination("host:/dest with space/")
        .build_args()
        .unwrap();
    let dd = args.iter().position(|x| x == "--").unwrap();
    assert_eq!(args[dd + 1], "/tmp/$(touch /tmp/pwned); x/");
    assert_eq!(args[dd + 2], "host:/dest with space/");
}

#[test]
fn ssh_key_path_with_whitespace_is_rejected() {
    let b = RsyncBuilder::new()
        .archive()
        .ssh(RsyncSsh {
            port: 22,
            identity_file: "/tmp/bad key".into(),
            known_hosts_file: "/tmp/kh".into(),
        })
        .source("/a/")
        .destination("h:/b/");
    assert!(b.build_args().is_err());
}

#[test]
fn missing_source_or_destination_is_rejected() {
    assert!(RsyncBuilder::new().archive().build_args().is_err());
}

#[test]
fn delete_only_when_requested_and_stays_in_options() {
    let args = base().delete().build_args().unwrap();
    assert!(args.iter().any(|i| i == "--delete"));
    // `--delete` must appear before the `--` path separator.
    let dd = args.iter().position(|x| x == "--").unwrap();
    let del = args.iter().position(|x| x == "--delete").unwrap();
    assert!(del < dd);
}
