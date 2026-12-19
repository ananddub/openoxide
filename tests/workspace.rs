use app::models::{InvitationStatus, Project, User, Workspace, WorkspaceInvitation, WorkspaceMember, WorkspaceRole};
use laravel::http::client::Attachment;
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;
use serde_json::json;

async fn user(email: &str) -> laravel::Result<User> {
    create!(User {
        name: "Worker",
        email: email,
        password: "password123",
    })
    .await
}

async fn fresh(user: &User) -> laravel::Result<User> {
    Ok(User::find(user.id).await?.expect("user"))
}

async fn project(user: &User, name: &str, workspace_id: Option<u64>) -> laravel::Result<Project> {
    create!(Project {
        user_id: user.id,
        workspace_id: workspace_id,
        name: name,
        slug: name,
    })
    .await
}

#[laravel::test]
async fn existing_records_belong_to_a_personal_workspace(app: Application) -> laravel::Result<()> {
    let owner = user("owner@example.com").await?;
    project(&owner, "legacy", None).await?;

    app.get("/projects")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("projects", 1)
        .equals("projects.0.name", "legacy")
        .equals("auth.workspaces.active.is_personal", true)
        .equals("auth.workspaces.active.role", "owner");

    let workspace = Workspace::active(&User::find(owner.id).await?.unwrap()).await?;
    assert!(workspace.workspace.is_personal);
    assert_eq!(
        Project::query().first().await?.unwrap().workspace_id,
        Some(workspace.id())
    );

    Ok(())
}

#[laravel::test]
async fn switching_workspaces_scopes_projects(app: Application) -> laravel::Result<()> {
    let owner = user("owner@example.com").await?;
    project(&owner, "personal-app", None).await?;

    app.post("/workspaces")
        .acting_as(&fresh(&owner).await?)
        .form([("name", "Client Co")])
        .await
        .assert_redirect_to("/workspace");

    app.get("/projects")
        .acting_as(&fresh(&owner).await?)
        .await
        .assert_inertia()
        .has_count("projects", 0)
        .equals("auth.workspaces.active.name", "Client Co");

    app.post("/projects")
        .acting_as(&fresh(&owner).await?)
        .json(json!({ "name": "client-app" }))
        .await
        .assert_redirect_to("/projects");

    app.get("/projects")
        .acting_as(&fresh(&owner).await?)
        .await
        .assert_inertia()
        .has_count("projects", 1)
        .equals("projects.0.name", "client-app");

    let personal = Workspace::for_user(owner.id)
        .await?
        .into_iter()
        .find(|(workspace, ..)| workspace.is_personal)
        .expect("personal workspace")
        .0;
    app.put("/active-workspace")
        .acting_as(&fresh(&owner).await?)
        .form([("workspace_id", personal.id.to_string())])
        .await
        .assert_redirect_to("/projects");

    app.get("/projects")
        .acting_as(&fresh(&owner).await?)
        .await
        .assert_inertia()
        .has_count("projects", 1)
        .equals("projects.0.name", "personal-app");

    Ok(())
}

#[laravel::test]
async fn cannot_switch_to_a_workspace_you_do_not_belong_to(app: Application) -> laravel::Result<()> {
    let owner = user("owner@example.com").await?;
    let stranger = user("stranger@example.com").await?;
    let theirs = Workspace::active(&owner).await?;

    app.put("/active-workspace")
        .acting_as(&stranger)
        .form([("workspace_id", theirs.id().to_string())])
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn personal_and_non_empty_workspaces_cannot_be_deleted(app: Application) -> laravel::Result<()> {
    let owner = user("owner@example.com").await?;
    let personal = Workspace::active(&owner).await?;

    app.delete(format!("/workspaces/{}", personal.id()))
        .acting_as(&owner)
        .await
        .assert_redirect();
    assert!(Workspace::find(personal.id()).await?.is_some());

    let extra = Workspace::open(&owner, "Extra", false).await?;
    project(&owner, "kept", Some(extra.id)).await?;
    app.delete(format!("/workspaces/{}", extra.id))
        .acting_as(&owner)
        .await
        .assert_redirect();
    assert!(Workspace::find(extra.id).await?.is_some());

    Project::query().delete().await?;
    app.delete(format!("/workspaces/{}", extra.id))
        .acting_as(&owner)
        .await
        .assert_redirect_to("/workspace");
    assert!(Workspace::find(extra.id).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn invited_user_joins_and_sees_shared_resources(app: Application) -> laravel::Result<()> {
    let owner = user("owner@example.com").await?;
    let invitee = user("invitee@example.com").await?;
    let team = Workspace::open(&owner, "Team", false).await?;
    team.switch_to(&owner).await?;
    project(&owner, "shared", Some(team.id)).await?;

    app.post("/workspace-invitations")
        .acting_as(&User::find(owner.id).await?.unwrap())
        .form([("email", "Invitee@Example.com"), ("role", "member")])
        .await
        .assert_redirect();
    let invitation = WorkspaceInvitation::query().first().await?.expect("invitation");
    assert_eq!(invitation.email, "invitee@example.com");
    assert_eq!(invitation.status, InvitationStatus::Pending);

    app.post(format!("/invitations/{}", invitation.token))
        .acting_as(&owner)
        .await
        .assert_not_found();

    app.post(format!("/invitations/{}", invitation.token))
        .acting_as(&invitee)
        .await
        .assert_redirect_to("/projects");

    let membership = WorkspaceMember::query()
        .filter(WorkspaceMember::user_id.eq(invitee.id) & WorkspaceMember::workspace_id.eq(team.id))
        .first()
        .await?
        .expect("membership");
    assert_eq!(membership.role, WorkspaceRole::Member);

    app.get("/projects")
        .acting_as(&User::find(invitee.id).await?.unwrap())
        .await
        .assert_inertia()
        .has_count("projects", 1)
        .equals("projects.0.name", "shared");

    app.post(format!("/invitations/{}", invitation.token))
        .acting_as(&invitee)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn members_cannot_manage_the_workspace(app: Application) -> laravel::Result<()> {
    let owner = user("owner@example.com").await?;
    let member = user("member@example.com").await?;
    let team = Workspace::open(&owner, "Team", false).await?;
    create!(WorkspaceMember {
        workspace_id: team.id,
        user_id: member.id,
        role: WorkspaceRole::Member,
    })
    .await?;
    team.switch_to(&member).await?;
    let member = User::find(member.id).await?.unwrap();

    app.post("/workspace-invitations")
        .acting_as(&member)
        .form([("email", "x@example.com"), ("role", "member")])
        .await
        .assert_forbidden();
    app.patch(format!("/workspaces/{}", team.id))
        .acting_as(&member)
        .form([("name", "Mine now")])
        .await
        .assert_forbidden();

    app.patch(format!("/workspaces/{}", team.id))
        .acting_as(&owner)
        .form([("name", "Renamed")])
        .await
        .assert_redirect();
    assert_eq!(Workspace::find(team.id).await?.unwrap().name, "Renamed");

    Ok(())
}

#[laravel::test]
async fn owner_manages_member_roles_and_removal(app: Application) -> laravel::Result<()> {
    let owner = user("owner@example.com").await?;
    let member = user("member@example.com").await?;
    let team = Workspace::open(&owner, "Team", false).await?;
    team.switch_to(&owner).await?;
    let owner = User::find(owner.id).await?.unwrap();
    let membership = create!(WorkspaceMember {
        workspace_id: team.id,
        user_id: member.id,
        role: WorkspaceRole::Member,
    })
    .await?;
    team.switch_to(&member).await?;

    app.patch(format!("/workspace-members/{}", membership.id))
        .acting_as(&owner)
        .form([("role", "admin")])
        .await
        .assert_redirect();
    assert_eq!(
        WorkspaceMember::find(membership.id).await?.unwrap().role,
        WorkspaceRole::Admin
    );

    app.delete(format!("/workspace-members/{}", membership.id))
        .acting_as(&owner)
        .await
        .assert_redirect();
    assert!(WorkspaceMember::find(membership.id).await?.is_none());
    assert_eq!(User::find(member.id).await?.unwrap().active_workspace_id, None);

    let owner_membership = WorkspaceMember::query()
        .filter(WorkspaceMember::user_id.eq(owner.id) & WorkspaceMember::workspace_id.eq(team.id))
        .first()
        .await?
        .unwrap();
    app.delete(format!("/workspace-members/{}", owner_membership.id))
        .acting_as(&owner)
        .await
        .assert_redirect();
    assert!(WorkspaceMember::find(owner_membership.id).await?.is_some());

    Ok(())
}

#[laravel::test]
async fn registration_opens_a_personal_workspace(app: Application) -> laravel::Result<()> {
    let created = User::register("First", "first@example.com", &"password123".into()).await?;

    let workspaces = Workspace::for_user(created.id).await?;
    assert_eq!(workspaces.len(), 1);
    assert!(workspaces[0].0.is_personal);
    assert_eq!(workspaces[0].1, WorkspaceRole::Owner);
    let _ = app;

    Ok(())
}

async fn team_with_member(owner: &User, member: &User, role: WorkspaceRole) -> laravel::Result<Workspace> {
    let team = Workspace::open(owner, "Team", false).await?;
    create!(WorkspaceMember {
        workspace_id: team.id,
        user_id: member.id,
        role: role,
    })
    .await?;
    team.switch_to(member).await?;

    Ok(team)
}

#[laravel::test]
async fn admins_and_owners_set_and_remove_the_workspace_photo(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let owner = user("owner@example.com").await?;
    let admin = user("admin@example.com").await?;
    let team = team_with_member(&owner, &admin, WorkspaceRole::Admin).await?;
    let admin = fresh(&admin).await?;

    app.post(format!("/workspaces/{}/photo", team.id))
        .acting_as(&admin)
        .attach("photo", Attachment::fake_image("logo.png", 64, 64))
        .await
        .assert_redirect();
    let first = Workspace::find(team.id).await?.unwrap().photo_path.expect("photo path");
    assert!(first.starts_with("workspace-photos/") && first.ends_with(".png"));
    disk.assert_exists(&first).await;

    app.post(format!("/workspaces/{}/photo", team.id))
        .acting_as(&owner)
        .attach("photo", Attachment::fake_image("again.png", 32, 32))
        .await
        .assert_redirect();
    let second = Workspace::find(team.id).await?.unwrap().photo_path.expect("photo path");
    assert_ne!(first, second);
    disk.assert_missing(&first).await;

    app.get(format!("/workspaces/{}/photo", team.id))
        .acting_as(&admin)
        .await
        .assert_ok();

    app.delete(format!("/workspaces/{}/photo", team.id))
        .acting_as(&admin)
        .await
        .assert_redirect();
    assert_eq!(Workspace::find(team.id).await?.unwrap().photo_path, None);
    disk.assert_missing(&second).await;

    Ok(())
}

#[laravel::test]
async fn members_cannot_change_the_workspace_photo(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let owner = user("owner@example.com").await?;
    let member = user("member@example.com").await?;
    let team = team_with_member(&owner, &member, WorkspaceRole::Member).await?;
    let member = fresh(&member).await?;

    app.post(format!("/workspaces/{}/photo", team.id))
        .acting_as(&owner)
        .attach("photo", Attachment::fake_image("logo.png", 64, 64))
        .await
        .assert_redirect();
    let path = Workspace::find(team.id).await?.unwrap().photo_path.expect("photo path");

    app.post(format!("/workspaces/{}/photo", team.id))
        .acting_as(&member)
        .attach("photo", Attachment::fake_image("mine.png", 64, 64))
        .await
        .assert_forbidden();
    app.delete(format!("/workspaces/{}/photo", team.id))
        .acting_as(&member)
        .await
        .assert_forbidden();
    assert_eq!(Workspace::find(team.id).await?.unwrap().photo_path, Some(path.clone()));
    disk.assert_exists(&path).await;

    app.get(format!("/workspaces/{}/photo", team.id))
        .acting_as(&member)
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test]
async fn photo_must_be_a_small_image_and_is_private_to_members(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let owner = user("owner@example.com").await?;
    let outsider = user("outsider@example.com").await?;
    let team = Workspace::open(&owner, "Team", false).await?;

    app.post(format!("/workspaces/{}/photo", team.id))
        .acting_as(&owner)
        .attach("photo", Attachment::fake("notes.pdf", 10))
        .await
        .assert_invalid(&["photo"]);
    app.post(format!("/workspaces/{}/photo", team.id))
        .acting_as(&owner)
        .attach(
            "photo",
            Attachment::from_data(b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>".to_vec(), "x.svg"),
        )
        .await
        .assert_invalid(&["photo"]);
    app.post(format!("/workspaces/{}/photo", team.id))
        .acting_as(&owner)
        .attach("photo", Attachment::fake("huge.png", 3_000))
        .await
        .assert_invalid(&["photo"]);
    assert_eq!(Workspace::find(team.id).await?.unwrap().photo_path, None);

    app.get(format!("/workspaces/{}/photo", team.id))
        .acting_as(&owner)
        .await
        .assert_not_found();
    app.post(format!("/workspaces/{}/photo", team.id))
        .acting_as(&outsider)
        .attach("photo", Attachment::fake_image("logo.png", 64, 64))
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn shared_props_carry_the_photo_url_and_settings_on_demand(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let owner = user("owner@example.com").await?;
    let team = Workspace::open(&owner, "Team", false).await?;
    team.switch_to(&owner).await?;
    let owner = fresh(&owner).await?;

    app.post(format!("/workspaces/{}/photo", team.id))
        .acting_as(&owner)
        .attach("photo", Attachment::fake_image("logo.png", 64, 64))
        .await
        .assert_redirect();

    let url = Workspace::find(team.id).await?.unwrap().photo_url().expect("photo url");
    app.get("/workspace")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("auth.workspaces.active.photo_url", url.as_str())
        .has_count("workspaceSettings.members", 1);

    Ok(())
}

#[laravel::test]
async fn members_star_workspaces_to_pin_them_to_the_top(app: Application) -> laravel::Result<()> {
    let owner = user("owner@example.com").await?;
    let teammate = user("teammate@example.com").await?;
    let personal = Workspace::active(&owner).await?;
    let team = team_with_member(&owner, &teammate, WorkspaceRole::Member).await?;
    let owner = fresh(&owner).await?;

    app.get("/projects")
        .acting_as(&owner)
        .await
        .assert_inertia()
        .equals("auth.workspaces.all.0.id", personal.id() as i64)
        .equals("auth.workspaces.all.0.starred", false);

    app.put(format!("/workspaces/{}/star", team.id))
        .acting_as(&owner)
        .json(json!({ "starred": true }))
        .await
        .assert_redirect();

    app.get("/projects")
        .acting_as(&owner)
        .await
        .assert_inertia()
        .equals("auth.workspaces.all.0.id", team.id as i64)
        .equals("auth.workspaces.all.0.starred", true)
        .equals("auth.workspaces.all.1.id", personal.id() as i64)
        .equals("auth.workspaces.all.1.starred", false);

    app.put(format!("/workspaces/{}/star", team.id))
        .acting_as(&owner)
        .json(json!({ "starred": false }))
        .await
        .assert_redirect();

    app.get("/projects")
        .acting_as(&owner)
        .await
        .assert_inertia()
        .equals("auth.workspaces.all.0.id", personal.id() as i64);

    Ok(())
}

#[laravel::test]
async fn stars_are_private_to_each_member(app: Application) -> laravel::Result<()> {
    let owner = user("owner@example.com").await?;
    let teammate = user("teammate@example.com").await?;
    let team = team_with_member(&owner, &teammate, WorkspaceRole::Member).await?;

    app.put(format!("/workspaces/{}/star", team.id))
        .acting_as(&fresh(&teammate).await?)
        .json(json!({ "starred": true }))
        .await
        .assert_redirect();

    let stars = |user_id: u64| async move {
        Workspace::for_user(user_id).await.map(|all| {
            all.into_iter()
                .find(|(w, ..)| w.id == team.id)
                .map(|(_, _, starred)| starred)
        })
    };
    assert_eq!(stars(teammate.id).await?, Some(true));
    assert_eq!(stars(owner.id).await?, Some(false));

    Ok(())
}

#[laravel::test]
async fn non_members_cannot_star_a_workspace(app: Application) -> laravel::Result<()> {
    let owner = user("owner@example.com").await?;
    let stranger = user("stranger@example.com").await?;
    let theirs = Workspace::active(&owner).await?;

    app.put(format!("/workspaces/{}/star", theirs.id()))
        .acting_as(&stranger)
        .json(json!({ "starred": true }))
        .await
        .assert_not_found();
    app.put("/workspaces/999999/star")
        .acting_as(&stranger)
        .json(json!({ "starred": true }))
        .await
        .assert_not_found();

    assert!(!Workspace::for_user(owner.id).await?[0].2);

    Ok(())
}
