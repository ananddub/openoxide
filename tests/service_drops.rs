use std::io::Write;

use app::jobs::deploy_service::{DeployPlan, plan_deploy};
use app::models::{Project, Server, Service, User};
use app::services::deploy::DropSource;
use app::services::deploy::archive::{self, ArchiveKind, build_path};
use flate2::Compression;
use flate2::write::GzEncoder;
use laravel::http::client::Attachment;
use laravel::model::{create, update};
use laravel::storage;
use laravel::testing::prelude::*;

enum Entry<'a> {
    File(&'a str),
    Dir(&'a str),
    Link(&'a str, &'a str),
    HardLink(&'a str, &'a str),
}

fn tar(entries: &[Entry]) -> Vec<u8> {
    let mut out = Vec::new();
    for entry in entries {
        let (name, flag, link, size) = match entry {
            Entry::File(name) => (*name, b'0', "", 5),
            Entry::Dir(name) => (*name, b'5', "", 0),
            Entry::Link(name, target) => (*name, b'2', *target, 0),
            Entry::HardLink(name, target) => (*name, b'1', *target, 0),
        };
        let mut block = [0u8; 512];
        block[..name.len()].copy_from_slice(name.as_bytes());
        block[100..107].copy_from_slice(b"0000644");
        block[124..135].copy_from_slice(format!("{size:011o}").as_bytes());
        block[156] = flag;
        block[157..157 + link.len()].copy_from_slice(link.as_bytes());
        block[257..263].copy_from_slice(b"ustar\0");
        block[148..156].fill(b' ');
        let sum: u32 = block.iter().map(|byte| u32::from(*byte)).sum();
        block[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        out.extend_from_slice(&block);
        if size > 0 {
            let mut data = [0u8; 512];
            data[..5].copy_from_slice(b"hello");
            out.extend_from_slice(&data);
        }
    }
    out.extend_from_slice(&[0u8; 1024]);
    out
}

fn tar_gz(entries: &[Entry]) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(&tar(entries)).unwrap();
    encoder.finish().unwrap()
}

/// A stored zip; `link` marks an entry as a symbolic link the way Unix zip tools do.
fn zip(entries: &[(&str, bool)]) -> Vec<u8> {
    let mut body = Vec::new();
    let mut directory = Vec::new();
    for (name, link) in entries {
        let offset = body.len() as u32;
        body.extend_from_slice(b"PK\x03\x04");
        body.extend_from_slice(&[20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        body.extend_from_slice(&[0; 4]);
        body.extend_from_slice(&0u32.to_le_bytes());
        body.extend_from_slice(&0u32.to_le_bytes());
        body.extend_from_slice(&(name.len() as u16).to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes());
        body.extend_from_slice(name.as_bytes());

        directory.extend_from_slice(b"PK\x01\x02");
        directory.extend_from_slice(&[20, 3, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        directory.extend_from_slice(&0u32.to_le_bytes());
        directory.extend_from_slice(&0u32.to_le_bytes());
        directory.extend_from_slice(&0u32.to_le_bytes());
        directory.extend_from_slice(&(name.len() as u16).to_le_bytes());
        directory.extend_from_slice(&[0; 8]);
        let mode: u32 = if *link { 0o120777 } else { 0o100644 };
        directory.extend_from_slice(&(mode << 16).to_le_bytes());
        directory.extend_from_slice(&offset.to_le_bytes());
        directory.extend_from_slice(name.as_bytes());
    }
    let mut out = body;
    let start = out.len() as u32;
    out.extend_from_slice(&directory);
    out.extend_from_slice(b"PK\x05\x06");
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(directory.len() as u32).to_le_bytes());
    out.extend_from_slice(&start.to_le_bytes());
    out.extend_from_slice(&[0; 2]);
    out
}

#[test]
fn an_archive_with_one_top_level_directory_builds_from_inside_it() {
    let nested = tar_gz(&[
        Entry::Dir("site/"),
        Entry::File("site/Dockerfile"),
        Entry::File("site/src/a.txt"),
    ]);
    let found = archive::inspect(&nested).unwrap();
    assert_eq!((found.kind, found.root.as_deref()), (ArchiveKind::TarGz, Some("site")));

    let flat = tar(&[Entry::File("Dockerfile"), Entry::File("site/a.txt")]);
    let found = archive::inspect(&flat).unwrap();
    assert_eq!((found.kind, found.root), (ArchiveKind::Tar, None));

    let macos = zip(&[("site/Dockerfile", false), ("__MACOSX/site/._Dockerfile", false)]);
    let found = archive::inspect(&macos).unwrap();
    assert_eq!((found.kind, found.root.as_deref()), (ArchiveKind::Zip, Some("site")));
}

#[test]
fn archives_that_reach_outside_their_directory_are_refused() {
    let escaping = [
        tar(&[Entry::File("../evil")]),
        tar(&[Entry::File("/etc/cron.d/evil")]),
        tar(&[Entry::File("app/../../evil")]),
        tar(&[Entry::Link("app/link", "../../etc")]),
        tar(&[Entry::Link("app/link", "/etc")]),
        tar(&[Entry::HardLink("app/link", "app/other")]),
        zip(&[("../evil", false)]),
        zip(&[("/etc/passwd", false)]),
        zip(&[("app/..\\evil", false)]),
        zip(&[("app/link", true)]),
    ];
    for bytes in escaping {
        assert!(
            archive::inspect(&bytes).is_err(),
            "{:?} should be refused",
            ArchiveKind::detect(&bytes)
        );
    }

    assert!(archive::inspect(&tar(&[Entry::Link("app/link", "../app/other")])).is_ok());
}

#[test]
fn only_archives_are_accepted_whatever_they_are_called() {
    assert!(archive::inspect(b"#!/bin/sh\nrm -rf /\n").is_err());
    assert!(archive::inspect(&[]).is_err());
    assert!(archive::inspect(&tar(&[])).is_err());
    let truncated = tar(&[Entry::File("app/a.txt")]);
    assert!(archive::inspect(&truncated[..600]).is_err());
    assert_eq!(ArchiveKind::of_path("drops/1/x.tar.gz"), Some(ArchiveKind::TarGz));
    assert_eq!(ArchiveKind::of_path("drops/1/x.exe"), None);
}

#[test]
fn a_build_path_cannot_leave_the_archive() {
    assert_eq!(build_path("/").unwrap(), "");
    assert_eq!(build_path(" ./apps/web/ ").unwrap(), "apps/web");
    for path in ["..", "a/../../b", "/../etc", "C:", "a\\b"] {
        assert!(build_path(path).is_err(), "{path}");
    }
}

async fn app_service(email: &str) -> laravel::Result<(User, Service)> {
    let user = create!(User {
        name: "Drop Owner",
        email: email,
        password: "password123",
    })
    .await?;
    let server = create!(Server {
        user_id: user.id,
        name: "node",
        host: "10.0.0.9",
    })
    .await?;
    let project = create!(Project {
        user_id: user.id,
        name: "drops",
        slug: "drops",
    })
    .await?;
    let service = create!(Service {
        project_id: project.id,
        server_id: Some(server.id),
        name: "site",
    })
    .await?;
    Ok((user, service))
}

#[laravel::test]
async fn an_uploaded_archive_is_kept_replaced_and_removed(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let (owner, service) = app_service("drop-owner@example.com").await?;
    let stranger = create!(User {
        name: "Stranger",
        email: "drop-stranger@example.com",
        password: "password123",
    })
    .await?;
    let url = format!("/services/{}/drop", service.id);
    let upload = |name: &str, bytes: Vec<u8>| Attachment::from_data(bytes, name);
    let site = tar_gz(&[Entry::File("site/Dockerfile")]);

    app.post(&url)
        .acting_as(&stranger)
        .attach("archive", upload("site.tar.gz", site.clone()))
        .await
        .assert_forbidden();

    app.post(&url)
        .acting_as(&owner)
        .attach("archive", upload("site.exe", site.clone()))
        .await
        .assert_invalid(&["archive"]);
    app.post(&url)
        .acting_as(&owner)
        .attach("archive", upload("site.zip", b"not an archive".to_vec()))
        .await
        .assert_invalid(&["archive"]);
    app.post(&url)
        .acting_as(&owner)
        .attach("archive", upload("evil.tar", tar(&[Entry::File("../evil")])))
        .await
        .assert_invalid(&["archive"]);
    app.post(&url)
        .acting_as(&owner)
        .form([("drop_build_path", "site")])
        .await
        .assert_invalid(&["archive"]);
    app.post(&url)
        .acting_as(&owner)
        .attach("archive", upload("site.tar.gz", site.clone()))
        .form([("drop_build_path", "../..")])
        .await
        .assert_invalid(&["drop_build_path"]);

    app.post(&url)
        .acting_as(&owner)
        .attach("archive", upload("site.tar.gz", site.clone()))
        .form([("drop_build_path", "web")])
        .await
        .assert_status(302);
    let first = Service::find_or_fail(service.id).await?;
    let first_path = first.drop_archive_path.clone().expect("stored archive");
    assert!(first_path.starts_with(&format!("drops/{}/", service.id)) && first_path.ends_with(".tar.gz"));
    assert_eq!(first.source_type.as_deref(), Some("DROP"));
    assert_eq!(first.drop_archive_name.as_deref(), Some("site.tar.gz"));
    assert_eq!(first.drop_archive_root.as_deref(), Some("site"));
    assert_eq!(first.drop_build_path.as_deref(), Some("web"));
    disk.assert_contents(&first_path, &site).await;

    let zipped = zip(&[("Dockerfile", false)]);
    app.post(&url)
        .acting_as(&owner)
        .attach("archive", upload("again.zip", zipped.clone()))
        .await
        .assert_status(302);
    let second = Service::find_or_fail(service.id).await?;
    let second_path = second.drop_archive_path.clone().expect("replacement archive");
    assert!(second_path.ends_with(".zip"));
    assert_eq!(second.drop_archive_root, None);
    assert_eq!(second.drop_build_path, None);
    disk.assert_missing(&first_path).await;
    disk.assert_contents(&second_path, &zipped).await;

    app.delete(&url).acting_as(&owner).await.assert_status(302);
    assert_eq!(Service::find_or_fail(service.id).await?.drop_archive_path, None);
    disk.assert_missing(&second_path).await;

    Ok(())
}

#[laravel::test]
async fn deleting_a_service_removes_its_archive(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let (owner, service) = app_service("drop-delete@example.com").await?;
    app.post(format!("/services/{}/drop", service.id))
        .acting_as(&owner)
        .attach(
            "archive",
            Attachment::from_data(tar(&[Entry::File("Dockerfile")]), "a.tar"),
        )
        .await
        .assert_status(302);
    let path = Service::find_or_fail(service.id).await?.drop_archive_path.unwrap();
    disk.assert_exists(&path).await;

    app.delete(format!("/services/{}", service.id))
        .acting_as(&owner)
        .await
        .assert_status(302);

    disk.assert_missing(&path).await;
    Ok(())
}

#[laravel::test]
async fn a_drop_service_plans_a_build_from_its_unpacked_archive(_app: Application) -> laravel::Result<()> {
    let (_, mut service) = app_service("drop-plan@example.com").await?;
    update!(service {
        source_type: Some("DROP")
    })
    .await?;
    let mut service = Service::find_or_fail(service.id).await?;
    assert!(plan_deploy(&service, "", 1).unwrap_err().contains("Upload an archive"));

    update!(service {
        drop_archive_path: Some("drops/1/abc.tar.gz"),
        drop_archive_root: Some("site"),
        drop_build_path: Some("web"),
    })
    .await?;
    let mut service = Service::find_or_fail(service.id).await?;
    let Ok(DeployPlan::App {
        dir,
        drop,
        repo_url,
        build,
        ..
    }) = plan_deploy(&service, "", 1)
    else {
        panic!("expected an app plan");
    };
    assert_eq!(
        drop,
        Some(DropSource {
            archive: "drops/1/abc.tar.gz".to_string(),
            kind: ArchiveKind::TarGz
        })
    );
    assert!(repo_url.is_empty());
    let source = format!("{dir}/site/web");
    let mentions = |text: &str| text.contains(&source);
    assert!(
        build
            .commands
            .iter()
            .any(|command| command.args.iter().any(|arg| mentions(arg)))
            || build.files.iter().any(|file| mentions(&format!("{file:?}"))),
        "{build:?}"
    );

    update!(service {
        drop_build_path: Some("../../etc")
    })
    .await?;
    let service = Service::find_or_fail(service.id).await?;
    assert!(plan_deploy(&service, "", 1).is_err());
    Ok(())
}
