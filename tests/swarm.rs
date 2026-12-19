use app::console::queue_swarm_syncs;
use app::events::{SwarmAction, SwarmOperationChanged, SwarmSnapshotsChanged};
use app::jobs::{RunSwarmOperation, SwarmOperation, SyncSwarm};
use app::models::{Server, ServerStatus, ServerTransport, SwarmSnapshot, User};
use app::services::swarm::{
    DemoteBlock, MoveBlock, NodeChange, NodeState, STALE_NODE_MESSAGE, SwarmNode, SwarmStatus, advertise_addr,
    demote_blocker, friendly_error, is_ghost_of, is_last_manager, is_last_manager_of_others, is_stale_raft_error,
    join_command, join_target, move_blocker, needs_drain_before_leave, panel_status_from, pins_state,
    registered_server, stateful_message, valid_label, verify_overlay,
};
use app::services::swarm_snapshots::{self, SyncRequest};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::{broadcast, queue};
use os::docker::core::types::{NodeAvailability, NodeRole, SwarmRole};
use serde_json::json;

async fn owner_and_stranger() -> laravel::Result<(User, User)> {
    let owner = create!(User {
        name: "Owner",
        email: "swarm-owner@example.com",
        password: "password123",
    })
    .await?;
    let stranger = create!(User {
        name: "Stranger",
        email: "swarm-stranger@example.com",
        password: "password123",
    })
    .await?;

    Ok((owner, stranger))
}

/// Pinned to the agent and not connected, so every cluster call stops at the transport.
async fn offline_server(owner: &User) -> laravel::Result<Server> {
    let mut server = create!(Server {
        user_id: owner.id,
        name: "swarm-node",
        host: "10.0.0.30",
    })
    .await?;
    update!(server {
        transport: ServerTransport::Agent,
    })
    .await?;

    Ok(server)
}

#[laravel::test]
async fn swarm_routes_need_a_session(app: Application) {
    app.get("/servers/1/swarm").await.assert_redirect_to("/login");
    app.get("/servers/1/swarm/join-tokens")
        .await
        .assert_redirect_to("/login");
    app.post("/servers/1/swarm").json(json!({})).await.assert_unauthorized();
    app.delete("/servers/1/swarm")
        .json(json!({}))
        .await
        .assert_unauthorized();
    app.patch("/servers/1/swarm/nodes/abc")
        .json(json!({ "role": "worker" }))
        .await
        .assert_unauthorized();
    app.delete("/servers/1/swarm/nodes/abc")
        .json(json!({}))
        .await
        .assert_unauthorized();
    app.post("/servers/1/swarm/joins")
        .json(json!({ "manager_server_id": 2 }))
        .await
        .assert_unauthorized();
    app.post("/servers/1/proxy/modes")
        .json(json!({ "mode": "swarm_service" }))
        .await
        .assert_unauthorized();
}

#[laravel::test]
async fn swarm_routes_are_only_for_the_server_owner(app: Application) -> laravel::Result<()> {
    let (owner, stranger) = owner_and_stranger().await?;
    let server = offline_server(&owner).await?;
    let base = format!("/servers/{}/swarm", server.id);

    app.get(&base).acting_as(&stranger).await.assert_forbidden();
    app.post(&base)
        .acting_as(&stranger)
        .json(json!({}))
        .await
        .assert_forbidden();
    app.delete(&base)
        .acting_as(&stranger)
        .json(json!({}))
        .await
        .assert_forbidden();
    app.get(format!("{base}/join-tokens"))
        .acting_as(&stranger)
        .await
        .assert_forbidden();
    app.patch(format!("{base}/nodes/abc"))
        .acting_as(&stranger)
        .json(json!({ "role": "worker" }))
        .await
        .assert_forbidden();
    app.delete(format!("{base}/nodes/abc"))
        .acting_as(&stranger)
        .json(json!({}))
        .await
        .assert_forbidden();

    Ok(())
}

#[laravel::test]
async fn an_unreachable_host_is_a_conflict_not_a_crash(app: Application) -> laravel::Result<()> {
    let (owner, _) = owner_and_stranger().await?;
    let server = offline_server(&owner).await?;
    let base = format!("/servers/{}/swarm", server.id);

    app.post(&base)
        .acting_as(&owner)
        .json(json!({}))
        .await
        .assert_conflict();
    app.get(format!("{base}/join-tokens"))
        .acting_as(&owner)
        .await
        .assert_conflict();
    app.delete(&base)
        .acting_as(&owner)
        .json(json!({}))
        .await
        .assert_conflict();

    Ok(())
}

#[laravel::test]
async fn node_changes_are_validated_before_docker_is_reached(app: Application) -> laravel::Result<()> {
    let (owner, _) = owner_and_stranger().await?;
    let server = offline_server(&owner).await?;
    let nodes = format!("/servers/{}/swarm/nodes", server.id);

    for (id, body) in [
        ("abc", json!({ "role": "owner" })),
        ("abc", json!({ "availability": "gone" })),
        ("abc", json!({})),
        ("--force", json!({ "role": "worker" })),
    ] {
        app.patch(format!("{nodes}/{id}"))
            .acting_as(&owner)
            .json(body)
            .await
            .assert_unprocessable();
    }
    app.delete(format!("{nodes}/--force"))
        .acting_as(&owner)
        .json(json!({}))
        .await
        .assert_unprocessable();

    // A valid change gets as far as the transport.
    app.patch(format!("{nodes}/abc123"))
        .acting_as(&owner)
        .json(json!({ "role": "manager", "availability": "drain" }))
        .await
        .assert_conflict();

    Ok(())
}

#[test]
fn the_advertise_address_is_the_hosts_own_ip() {
    assert_eq!(advertise_addr("203.0.113.9", None).as_deref(), Some("203.0.113.9"));
    assert_eq!(
        advertise_addr("node.example.com", Some("203.0.113.10")).as_deref(),
        Some("203.0.113.10")
    );
    assert_eq!(advertise_addr("node.example.com", None), None);
    assert_eq!(advertise_addr("127.0.0.1", None), None);
    assert_eq!(advertise_addr("0.0.0.0", Some("not-an-ip")), None);
}

#[test]
fn join_commands_target_the_manager_port() {
    assert_eq!(join_target("10.0.0.5"), "10.0.0.5:2377");
    assert_eq!(join_target("fd00::5"), "[fd00::5]:2377");
    assert_eq!(
        join_command("SWMTKN-1-abc", "10.0.0.5:2377"),
        "docker swarm join --token SWMTKN-1-abc 10.0.0.5:2377"
    );
}

#[laravel::test]
async fn joining_and_switching_the_proxy_are_only_for_the_server_owner(app: Application) -> laravel::Result<()> {
    let (owner, stranger) = owner_and_stranger().await?;
    let server = offline_server(&owner).await?;

    app.post(format!("/servers/{}/swarm/joins", server.id))
        .acting_as(&stranger)
        .json(json!({ "manager_server_id": 1 }))
        .await
        .assert_forbidden();
    app.post(format!("/servers/{}/proxy/modes", server.id))
        .acting_as(&stranger)
        .json(json!({ "mode": "swarm_service" }))
        .await
        .assert_forbidden();

    Ok(())
}

#[laravel::test]
async fn a_join_is_checked_before_any_docker_command(app: Application) -> laravel::Result<()> {
    let (owner, stranger) = owner_and_stranger().await?;
    let server = offline_server(&owner).await?;
    let manager = offline_server(&owner).await?;
    let foreign = offline_server(&stranger).await?;
    let url = format!("/servers/{}/swarm/joins", server.id);

    for body in [
        json!({ "manager_server_id": server.id }),
        json!({ "manager_server_id": 999_999 }),
        json!({ "manager_server_id": foreign.id }),
        json!({ "manager_server_id": manager.id, "role": "owner" }),
    ] {
        app.post(&url).acting_as(&owner).json(body).await.assert_unprocessable();
    }

    // A valid request gets as far as the transport.
    app.post(&url)
        .acting_as(&owner)
        .json(json!({ "manager_server_id": manager.id, "role": "manager" }))
        .await
        .assert_conflict();

    Ok(())
}

#[laravel::test]
async fn node_labels_are_validated(app: Application) -> laravel::Result<()> {
    let (owner, _) = owner_and_stranger().await?;
    let server = offline_server(&owner).await?;
    let node = format!("/servers/{}/swarm/nodes/abc123", server.id);

    for body in [
        json!({ "add_labels": { "com.docker.swarm.x": "1" } }),
        json!({ "add_labels": { "-flag": "1" } }),
        json!({ "add_labels": { "zone": "a b; reboot" } }),
        json!({ "remove_labels": ["--force"] }),
    ] {
        app.patch(&node)
            .acting_as(&owner)
            .json(body)
            .await
            .assert_unprocessable();
    }
    app.patch(&node)
        .acting_as(&owner)
        .json(json!({ "add_labels": { "openoxide.edge": "true" }, "remove_labels": ["old"] }))
        .await
        .assert_conflict();

    Ok(())
}

#[laravel::test]
async fn the_proxy_mode_switch_checks_the_server_first(app: Application) -> laravel::Result<()> {
    let (owner, _) = owner_and_stranger().await?;
    let server = offline_server(&owner).await?;
    let url = format!("/servers/{}/proxy/modes", server.id);

    app.post(&url)
        .acting_as(&owner)
        .json(json!({ "mode": "kubernetes" }))
        .await
        .assert_unprocessable();
    app.post(&url)
        .acting_as(&owner)
        .json(json!({}))
        .await
        .assert_unprocessable();
    // Already a container, so there is nothing to switch.
    app.post(&url)
        .acting_as(&owner)
        .json(json!({ "mode": "container" }))
        .await
        .assert_conflict();
    // Swarm service mode needs the server to be a manager.
    app.post(&url)
        .acting_as(&owner)
        .json(json!({ "mode": "swarm_service" }))
        .await
        .assert_conflict();

    let mut manager = Server::find_or_fail(server.id).await?;
    update!(manager {
        swarm_role: Some("manager"),
        proxy_mode: "swarm_service",
    })
    .await?;
    // Now it is already a Swarm service.
    app.post(&url)
        .acting_as(&owner)
        .json(json!({ "mode": "swarm_service" }))
        .await
        .assert_conflict();

    Ok(())
}

#[laravel::test]
async fn cluster_commands_go_to_the_manager_never_to_a_worker(_app: Application) -> laravel::Result<()> {
    let (owner, stranger) = owner_and_stranger().await?;
    let mut manager = offline_server(&owner).await?;
    update!(manager {
        swarm_role: Some("manager"),
        swarm_manager_server_id: Some(manager.id),
    })
    .await?;
    let mut worker = offline_server(&owner).await?;
    update!(worker {
        swarm_role: Some("worker"),
        swarm_manager_server_id: Some(manager.id),
    })
    .await?;
    let standalone = offline_server(&owner).await?;
    let mut orphan = offline_server(&owner).await?;
    update!(orphan {
        swarm_role: Some("worker"),
    })
    .await?;
    let mut borrowed = offline_server(&owner).await?;
    let foreign = offline_server(&stranger).await?;
    update!(borrowed {
        swarm_role: Some("worker"),
        swarm_manager_server_id: Some(foreign.id),
    })
    .await?;

    assert_eq!(manager.control_server().await.unwrap().id, manager.id);
    assert_eq!(worker.control_server().await.unwrap().id, manager.id);
    assert_eq!(standalone.control_server().await.unwrap().id, standalone.id);
    assert!(orphan.control_server().await.unwrap_err().contains("worker"));
    // Another user's manager is never used, even if the id was stored.
    assert!(borrowed.control_server().await.is_err());

    Ok(())
}

#[test]
fn an_overlay_network_must_be_a_swarm_scoped_overlay() {
    assert!(verify_overlay("openoxide-swarm", "overlay", "swarm").is_ok());
    let bridge = verify_overlay("openoxide-swarm", "bridge", "local").unwrap_err();
    assert!(bridge.contains("openoxide-swarm") && bridge.contains("not a Swarm overlay"));
    assert!(verify_overlay("openoxide-swarm", "overlay", "local").is_err());
}

#[test]
fn node_labels_exclude_reserved_prefixes_and_flag_lookalikes() {
    assert!(valid_label("openoxide.edge", "true"));
    assert!(valid_label("zone", "eu-west_1"));
    assert!(valid_label("old", ""));
    assert!(!valid_label("com.docker.swarm.x", "1"));
    assert!(!valid_label("io.docker.x", "1"));
    assert!(!valid_label("-flag", "1"));
    assert!(!valid_label("", "1"));
    assert!(!valid_label("zone", "a b"));
    assert!(!valid_label("zone", "$(id)"));
    assert!(!valid_label("a;b", "1"));
}

#[test]
fn only_a_manager_alone_in_its_cluster_is_the_last_manager() {
    let status = |manager, managers| SwarmStatus {
        manager,
        managers,
        ..SwarmStatus::default()
    };
    assert!(is_last_manager(&status(true, 1)));
    assert!(!is_last_manager(&status(true, 3)));
    assert!(!is_last_manager(&status(false, 1)));
}

#[test]
fn the_panel_service_status_is_read_from_the_inspect_json() {
    let inspect = json!({
        "Spec": {
            "Mode": { "Replicated": { "Replicas": 1 } },
            "TaskTemplate": { "ContainerSpec": { "Image": "dubeyanand/openoxide:v1@sha256:0123456789abcdef0123" } },
        },
        "UpdateStatus": { "State": "updating", "Message": "update in progress" },
    });
    let status = panel_status_from(&inspect, 1, "openoxide-panel_panel");

    assert_eq!(status.image.as_deref(), Some("dubeyanand/openoxide:v1"));
    assert_eq!(status.image_digest.as_deref(), Some("sha256:0123456789abcdef0123"));
    assert_eq!((status.replicas_desired, status.replicas_running), (1, 1));
    assert_eq!(status.update_state.as_deref(), Some("updating"));

    let bare = panel_status_from(&json!({}), 0, "x");
    assert_eq!((bare.replicas_desired, bare.update_state), (0, None));
}

#[laravel::test]
async fn only_servers_that_opted_into_swarm_are_synced(_app: Application) -> laravel::Result<()> {
    let (owner, _) = owner_and_stranger().await?;
    let standalone = offline_server(&owner).await?;
    let mut clustered = offline_server(&owner).await?;
    update!(clustered {
        swarm_state: Some("active"),
    })
    .await?;
    let queue = laravel::queue::fake();

    queue_swarm_syncs().await?;

    queue.assert_pushed::<SyncSwarm>();
    queue.assert_pushed_times::<SyncSwarm>(1);
    assert_ne!(standalone.id, clustered.id);

    Ok(())
}

#[laravel::test]
async fn an_unreachable_server_keeps_its_cached_swarm_state(_app: Application) -> laravel::Result<()> {
    let (owner, _) = owner_and_stranger().await?;
    let mut server = offline_server(&owner).await?;
    update!(server {
        swarm_state: Some("active"),
        swarm_role: Some("worker"),
    })
    .await?;

    SyncSwarm { server_id: server.id }.handle().await?;
    SyncSwarm { server_id: 999_999 }.handle().await?;

    let after = Server::find_or_fail(server.id).await?;
    assert_eq!(after.swarm_state.as_deref(), Some("active"));
    assert_eq!(after.swarm_role.as_deref(), Some("worker"));

    Ok(())
}

#[laravel::test]
async fn swarm_page_requires_login_and_lists_only_owners_servers(app: Application) -> laravel::Result<()> {
    let (owner, stranger) = owner_and_stranger().await?;
    offline_server(&owner).await?;
    let mut manager = create!(Server {
        user_id: owner.id,
        name: "manager-node",
        host: "10.0.0.11",
    })
    .await?;
    update!(manager {
        swarm_state: Some("active"),
        swarm_role: Some("manager"),
    })
    .await?;
    create!(Server {
        user_id: stranger.id,
        name: "stranger-node",
        host: "10.0.0.12",
    })
    .await?;

    app.get("/swarm").await.assert_redirect();

    let page = app.get("/swarm").acting_as(&owner).await;
    page.assert_ok();
    page.assert_inertia()
        .component("Swarm")
        .has_count("servers", 2)
        .equals("allServers", true)
        .equals("selectedServerId", json!(null));

    app.get(&format!("/swarm?server={}", manager.id))
        .acting_as(&owner)
        .await
        .assert_inertia()
        .equals("allServers", false)
        .equals("selectedServerId", manager.id);

    Ok(())
}

#[laravel::test]
async fn the_all_view_lists_each_cluster_once_through_an_online_manager(app: Application) -> laravel::Result<()> {
    let (owner, _) = owner_and_stranger().await?;
    let mut offline_manager = offline_server(&owner).await?;
    update!(offline_manager {
        swarm_role: Some("manager"),
        swarm_cluster_id: Some("cluster-a"),
    })
    .await?;
    let mut online_manager = offline_server(&owner).await?;
    update!(online_manager {
        swarm_role: Some("manager"),
        swarm_cluster_id: Some("cluster-a"),
        status: ServerStatus::Online,
    })
    .await?;
    let mut other = offline_server(&owner).await?;
    update!(other {
        swarm_role: Some("manager"),
        swarm_cluster_id: Some("cluster-b"),
    })
    .await?;
    offline_server(&owner).await?;

    app.get("/swarm?server=all")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Swarm")
        .equals("allServers", true)
        .equals("selectedServerId", json!(null))
        .equals("clusters.0.cluster_id", "cluster-a")
        .equals("clusters.0.server_id", online_manager.id)
        .equals("clusters.1.server_id", other.id)
        .missing("clusters.2");

    app.get(&format!("/swarm?server={}", other.id))
        .acting_as(&owner)
        .await
        .assert_inertia()
        .equals("allServers", false)
        .equals("clusters", json!([]));

    Ok(())
}

fn swarm_node(id: &str, hostname: &str, addr: &str) -> SwarmNode {
    SwarmNode {
        id: id.to_string(),
        hostname: hostname.to_string(),
        role: NodeRole::Worker,
        availability: NodeAvailability::Active,
        status: NodeState::Ready,
        addr: addr.to_string(),
        leader: false,
        reachability: None,
        engine_version: String::new(),
        labels: Default::default(),
        current: false,
    }
}

#[laravel::test]
async fn an_online_node_is_matched_to_its_registered_server(_app: Application) -> laravel::Result<()> {
    let (owner, _) = owner_and_stranger().await?;
    let by_addr = create!(Server {
        user_id: owner.id,
        name: "a",
        host: "10.0.0.41"
    })
    .await?;
    let by_ip = create!(Server {
        user_id: owner.id,
        name: "b",
        host: "vps.example.com"
    })
    .await?;
    let mut by_ip = by_ip;
    update!(by_ip {
        public_ip: Some("203.0.113.7")
    })
    .await?;
    let mut linked = create!(Server {
        user_id: owner.id,
        name: "c",
        host: "10.0.0.43"
    })
    .await?;
    update!(linked {
        swarm_node_id: Some("nodec")
    })
    .await?;
    let servers = vec![by_addr.clone(), by_ip.clone(), linked.clone()];

    assert_eq!(
        registered_server(&servers, &swarm_node("x1", "h1", "10.0.0.41")).map(|s| s.id),
        Some(by_addr.id)
    );
    assert_eq!(
        registered_server(&servers, &swarm_node("x2", "h2", "203.0.113.7")).map(|s| s.id),
        Some(by_ip.id)
    );
    assert_eq!(
        registered_server(&servers, &swarm_node("nodec", "h3", "192.0.2.1")).map(|s| s.id),
        Some(linked.id)
    );
    assert!(registered_server(&servers, &swarm_node("x4", "h4", "192.0.2.9")).is_none());
    assert!(registered_server(&servers, &swarm_node("x5", "h5", "")).is_none());

    Ok(())
}

fn manager_node(id: &str, leader: bool) -> SwarmNode {
    SwarmNode {
        role: NodeRole::Manager,
        leader,
        ..swarm_node(id, id, "")
    }
}

#[test]
fn a_one_node_cluster_leader_can_be_removed() {
    let leader = manager_node("a", true);
    assert!(!is_last_manager_of_others(std::slice::from_ref(&leader), &leader));
}

#[test]
fn a_leader_can_be_removed_while_another_manager_exists() {
    let leader = manager_node("a", true);
    let listed = vec![leader.clone(), manager_node("b", false), swarm_node("w", "w", "")];
    assert!(!is_last_manager_of_others(&listed, &leader));
}

#[test]
fn the_last_manager_cannot_be_removed_while_workers_remain() {
    let leader = manager_node("a", true);
    let listed = vec![leader.clone(), swarm_node("w", "w", "")];
    assert!(is_last_manager_of_others(&listed, &leader));
    assert!(!is_last_manager_of_others(&listed, &listed[1]));
}

#[test]
fn common_swarm_errors_read_as_plain_english() {
    use app::services::swarm::friendly_error;

    for (raw, expected) in [
        (
            "dial tcp 10.0.0.2:2377: connect: connection refused",
            "Could not reach the other server",
        ),
        (
            "manager stopped: can't initialize raft node: could not connect to prospective new cluster member using its advertised address: dial tcp 1.2.3.4:2377: connect: connection refused",
            "behind NAT",
        ),
        ("Error response from daemon: rpc error: no quorum", "lost quorum"),
        ("This node is already part of a swarm", "already part of a Swarm"),
        ("node abc is not down and can't be removed", "still connected"),
    ] {
        assert!(friendly_error(raw).contains(expected), "{raw}");
    }
    assert_eq!(friendly_error("something else"), "something else");
}

#[test]
fn an_unreachable_manager_candidate_is_explained_by_name_and_address() {
    let message = app::services::swarm::unreachable_manager_message("fedora", "115.99.216.68");
    assert!(
        message.contains("fedora (115.99.216.68) cannot be a manager"),
        "{message}"
    );
    assert!(message.contains("stays a worker"), "{message}");
}

#[test]
fn a_raft_membership_error_triggers_the_reattach_and_reads_as_plain_english() {
    let raw =
        "Error response from daemon: rpc error: code = FailedPrecondition desc = can't find manager in raft memberlist";
    assert!(is_stale_raft_error(raw));
    // The same error after `friendly_error` has already reworded it.
    assert!(is_stale_raft_error(&friendly_error(raw)));
    assert!(!is_stale_raft_error("node abc is not down and can't be removed"));
    assert!(!is_stale_raft_error("rpc error: no quorum"));

    let friendly = friendly_error(raw);
    assert!(friendly.contains("lost track of this node"));
    assert!(!friendly.contains("raft"));
    assert!(!STALE_NODE_MESSAGE.to_lowercase().contains("raft"));
}

fn reachable_manager(id: &str) -> SwarmNode {
    SwarmNode {
        reachability: Some("reachable".to_string()),
        ..manager_node(id, false)
    }
}

#[test]
fn a_manager_cannot_step_down_when_the_other_manager_is_unreachable() {
    let target = reachable_manager("a");
    let unreachable = SwarmNode {
        reachability: Some("unreachable".to_string()),
        ..manager_node("b", false)
    };
    let down = SwarmNode {
        status: NodeState::Down,
        ..reachable_manager("c")
    };
    let listed = vec![target.clone(), unreachable, down, swarm_node("w", "w", "")];
    assert_eq!(
        demote_blocker(&listed, &target, false),
        Some(DemoteBlock::NoReachableManager)
    );

    let healthy = vec![target.clone(), reachable_manager("b")];
    assert_eq!(demote_blocker(&healthy, &target, false), None);
}

#[test]
fn the_manager_running_the_panel_cannot_step_down() {
    let target = reachable_manager("a");
    let listed = vec![target.clone(), reachable_manager("b")];
    assert_eq!(demote_blocker(&listed, &target, true), Some(DemoteBlock::HostsPanel));
    assert_eq!(demote_blocker(&listed, &target, false), None);
}

#[test]
fn promoting_a_worker_is_never_blocked() {
    let worker = swarm_node("w", "w", "");
    assert_eq!(demote_blocker(std::slice::from_ref(&worker), &worker, true), None);
}

#[test]
fn a_node_with_running_tasks_is_drained_before_swarm_leave_force() {
    assert!(needs_drain_before_leave(1));
    assert!(!needs_drain_before_leave(0));
}

#[test]
fn services_with_local_data_or_a_pin_block_the_leave_fallback() {
    let db = json!({"Spec": {"TaskTemplate": {"ContainerSpec": {"Mounts": [{"Type": "volume", "Source": "pg"}]}}}});
    let bind = json!({"Spec": {"TaskTemplate": {"ContainerSpec": {"Mounts": [{"Type": "bind"}]}}}});
    let traefik = json!({"Spec": {"TaskTemplate": {"Placement": {"Constraints": ["node.role == manager"]}}}});
    let pinned = json!({"Spec": {"TaskTemplate": {"Placement": {"Constraints": ["node.hostname==db1"]}}}});
    for service in [db, bind, traefik, pinned] {
        assert!(pins_state(&service));
    }
    assert!(stateful_message(&["pg".to_string()]).contains("pg"));
}

#[test]
fn stateless_services_do_not_block_the_leave_fallback() {
    let web = json!({"Spec": {"TaskTemplate": {
        "ContainerSpec": {"Mounts": [{"Type": "tmpfs"}]},
        "Placement": {"Constraints": ["node.role!=manager"]}
    }}});
    assert!(!pins_state(&web));
    assert!(!pins_state(&json!({"Spec": {"TaskTemplate": {}}})));
}

#[test]
fn promote_and_demote_stay_allowed_for_a_healthy_cluster() {
    let target = reachable_manager("m1");
    let listed = vec![target.clone(), reachable_manager("m2")];
    assert_eq!(demote_blocker(&listed, &target, false), None);
}

#[laravel::test]
async fn any_node_of_the_same_machine_is_a_ghost_in_another_cluster(_app: Application) -> laravel::Result<()> {
    let (owner, _) = owner_and_stranger().await?;
    let server = create!(Server {
        user_id: owner.id,
        name: "localhost",
        host: "10.0.0.50"
    })
    .await?;

    let mut down = swarm_node("old", "other", "10.0.0.50");
    down.status = NodeState::Down;
    assert!(is_ghost_of(&server, &down));

    let ready = swarm_node("live", "other", "10.0.0.50");
    assert!(is_ghost_of(&server, &ready));

    let mut stranger = swarm_node("x", "x", "10.0.0.99");
    stranger.status = NodeState::Down;
    assert!(!is_ghost_of(&server, &stranger));

    Ok(())
}

#[test]
fn a_move_is_blocked_by_the_panel_stateful_services_or_no_reschedule_target() {
    let leaving = swarm_node("a", "a", "10.0.0.1");
    let alone = [leaving.clone()];
    let pg = vec!["db_pg".to_string()];

    assert_eq!(move_blocker(&alone, "a", true, &[], 0), Some(MoveBlock::HostsPanel));
    assert_eq!(
        move_blocker(&alone, "a", false, &pg, 1),
        Some(MoveBlock::Stateful(pg.clone()))
    );
    assert_eq!(
        move_blocker(&alone, "a", false, &[], 2),
        Some(MoveBlock::NowhereToReschedule)
    );
    assert_eq!(move_blocker(&alone, "a", false, &[], 0), None);

    let mut drained = swarm_node("b", "b", "10.0.0.2");
    drained.availability = NodeAvailability::Drain;
    assert_eq!(
        move_blocker(&[leaving.clone(), drained], "a", false, &[], 1),
        Some(MoveBlock::NowhereToReschedule)
    );
    let peer = swarm_node("c", "c", "10.0.0.3");
    assert_eq!(move_blocker(&[leaving, peer], "a", false, &[], 1), None);
}

#[test]
fn move_blocks_map_to_conflict_codes_with_plain_messages() {
    assert_eq!(MoveBlock::LastManager.code(), "swarm_active");
    assert_eq!(MoveBlock::HostsPanel.code(), "hosts_panel");
    assert_eq!(MoveBlock::Stateful(vec!["pg".into()]).code(), "stateful_services");
    assert!(MoveBlock::Stateful(vec!["pg".into()]).message().contains("pg"));
    assert_eq!(MoveBlock::NowhereToReschedule.code(), "no_reschedule_target");
    assert!(MoveBlock::HostsPanel.message().contains("panel"));
}

#[test]
fn operations_report_the_action_they_perform() {
    let change = |role| NodeChange {
        role,
        ..NodeChange::default()
    };
    let update = |role| SwarmOperation::UpdateNode {
        server_id: 1,
        node_id: "abc".into(),
        change: change(role),
    };

    assert_eq!(update(Some(NodeRole::Manager)).action(), SwarmAction::Promote);
    assert_eq!(update(Some(NodeRole::Worker)).action(), SwarmAction::Demote);
    assert_eq!(update(None).action(), SwarmAction::Update);
    assert_eq!(update(None).node_id(), Some("abc"));
    assert_eq!(SwarmOperation::Init { server_id: 1 }.action(), SwarmAction::Init);
    assert_eq!(
        SwarmOperation::Leave {
            server_id: 1,
            force: false
        }
        .node_id(),
        None
    );
    for (moving, action) in [(false, SwarmAction::Join), (true, SwarmAction::Move)] {
        let join = SwarmOperation::Join {
            server_id: 1,
            manager_server_id: 2,
            role: SwarmRole::Worker,
            moving,
        };
        assert_eq!(join.action(), action);
    }
}

#[laravel::test]
async fn queueing_an_operation_broadcasts_it_to_the_owner(_app: Application) -> laravel::Result<()> {
    let (owner, _) = owner_and_stranger().await?;
    let queue = queue::fake();
    let broadcasts = broadcast::fake();

    let operation_id = RunSwarmOperation::enqueue(
        owner.id,
        Some("cluster-1".into()),
        SwarmOperation::Init { server_id: 7 },
    )
    .await?;

    queue.assert_pushed_times::<RunSwarmOperation>(1);
    broadcasts.assert_broadcasted_where::<SwarmOperationChanged>(|event| {
        event.channels == [format!("private-user.{}", owner.id)]
            && event.payload["operation_id"] == operation_id.as_str()
            && event.payload["phase"] == "queued"
            && event.payload["action"] == "init"
            && event.payload["server_id"] == 7
            && event.payload["cluster_id"] == "cluster-1"
    });

    Ok(())
}

#[laravel::test]
async fn a_failed_operation_broadcasts_why_instead_of_hanging(_app: Application) -> laravel::Result<()> {
    let (owner, _) = owner_and_stranger().await?;
    let server = offline_server(&owner).await?;
    let broadcasts = broadcast::fake();

    RunSwarmOperation {
        operation_id: "op-1".into(),
        user_id: owner.id,
        cluster_id: None,
        operation: SwarmOperation::Leave {
            server_id: server.id,
            force: false,
        },
    }
    .handle()
    .await?;

    broadcasts.assert_broadcasted_times::<SwarmOperationChanged>(2);
    broadcasts.assert_broadcasted_where::<SwarmOperationChanged>(|event| {
        event.payload["operation_id"] == "op-1" && event.payload["phase"] == "started"
    });
    broadcasts.assert_broadcasted_where::<SwarmOperationChanged>(|event| {
        event.payload["phase"] == "failed"
            && event.payload["action"] == "leave"
            && event.payload["code"] == "host_unavailable"
            && event.payload["message"].is_string()
    });

    Ok(())
}

#[laravel::test]
async fn an_operation_on_a_missing_server_fails_cleanly(_app: Application) -> laravel::Result<()> {
    let (owner, _) = owner_and_stranger().await?;
    let broadcasts = broadcast::fake();

    RunSwarmOperation {
        operation_id: "op-2".into(),
        user_id: owner.id,
        cluster_id: None,
        operation: SwarmOperation::Init { server_id: 999_999 },
    }
    .handle()
    .await?;

    broadcasts.assert_broadcasted_where::<SwarmOperationChanged>(|event| {
        event.payload["phase"] == "failed" && event.payload["code"] == "invalid_input"
    });

    Ok(())
}

fn overview_json() -> String {
    json!({
        "status": {
            "state": "active", "active": true, "manager": true, "node_id": "n1", "node_addr": "10.0.0.30",
            "nodes": 1, "managers": 1, "cluster_id": "c1", "error": null
        },
        "nodes": [],
        "nodes_error": null,
        "control_server_id": null
    })
    .to_string()
}

async fn snapshot_aged(server: &Server, seconds: u64) -> laravel::Result<()> {
    create!(SwarmSnapshot {
        server_id: server.id,
        state: Some(overview_json().as_str()),
        synced_at: Some(app::services::agent::seconds_ago(seconds)),
    })
    .await?;

    Ok(())
}

#[laravel::test]
async fn a_fresh_snapshot_is_served_without_any_sync(_app: Application) -> laravel::Result<()> {
    let (owner, _) = owner_and_stranger().await?;
    let server = offline_server(&owner).await?;
    snapshot_aged(&server, 5).await?;
    let queue = laravel::queue::fake();

    for _ in 0..10 {
        assert_eq!(swarm_snapshots::request(server.id, false).await?, SyncRequest::Fresh);
    }

    queue.assert_pushed_times::<SyncSwarm>(0);

    Ok(())
}

#[laravel::test]
async fn concurrent_requests_for_a_stale_snapshot_queue_one_sync(_app: Application) -> laravel::Result<()> {
    let (owner, _) = owner_and_stranger().await?;
    let server = offline_server(&owner).await?;
    snapshot_aged(&server, 300).await?;
    let queue = laravel::queue::fake();

    assert_eq!(swarm_snapshots::request(server.id, false).await?, SyncRequest::Queued);
    for _ in 0..9 {
        assert_eq!(swarm_snapshots::request(server.id, false).await?, SyncRequest::InFlight);
    }
    // A manual refresh joins the sync in flight instead of starting another.
    assert_eq!(swarm_snapshots::request(server.id, true).await?, SyncRequest::InFlight);
    queue.assert_pushed_times::<SyncSwarm>(1);

    swarm_snapshots::release(server.id).await?;
    assert_eq!(swarm_snapshots::request(server.id, true).await?, SyncRequest::Queued);
    queue.assert_pushed_times::<SyncSwarm>(2);

    Ok(())
}

#[laravel::test]
async fn a_sync_stores_and_pushes_the_snapshot_and_frees_the_server(_app: Application) -> laravel::Result<()> {
    let (owner, _) = owner_and_stranger().await?;
    let server = offline_server(&owner).await?;
    snapshot_aged(&server, 300).await?;
    let queue = laravel::queue::fake();
    let broadcasts = broadcast::fake();
    swarm_snapshots::request(server.id, false).await?;
    queue.assert_pushed_times::<SyncSwarm>(1);

    SyncSwarm { server_id: server.id }.handle().await?;

    // The host is unreachable: the last good overview stays, with the reason attached.
    let row = SwarmSnapshot::query()
        .filter(SwarmSnapshot::server_id.eq(server.id))
        .first()
        .await?
        .expect("snapshot row");
    assert!(row.overview().is_some_and(|overview| overview.status.active));
    assert!(row.error.is_some());
    assert!(row.sync_until.is_none());
    broadcasts.assert_broadcasted_where::<SwarmSnapshotsChanged>(|event| {
        let snapshot = &event.payload["snapshots"][0];
        event.payload["snapshots"].as_array().is_some_and(|all| all.len() == 1)
            && snapshot["server_id"] == server.id
            && snapshot["overview"]["status"]["active"] == true
            && event.payload["servers"]
                .as_array()
                .is_some_and(|all| all.iter().any(|state| state["id"] == server.id))
    });

    Ok(())
}

#[laravel::test]
async fn the_swarm_page_carries_cached_snapshots_and_syncs_only_when_stale(app: Application) -> laravel::Result<()> {
    let (owner, _) = owner_and_stranger().await?;
    let mut manager = offline_server(&owner).await?;
    update!(manager {
        swarm_role: Some("manager"),
        swarm_cluster_id: Some("c1"),
    })
    .await?;
    snapshot_aged(&manager, 5).await?;
    let queue = laravel::queue::fake();

    for _ in 0..3 {
        app.get("/swarm")
            .acting_as(&owner)
            .await
            .assert_inertia()
            .component("Swarm")
            .has_count("initialSnapshots", 1);
    }
    queue.assert_pushed_times::<SyncSwarm>(0);

    let other = offline_server(&owner).await?;
    let mut worker = other;
    update!(worker {
        swarm_role: Some("manager"),
        swarm_cluster_id: Some("c2"),
    })
    .await?;
    for _ in 0..3 {
        app.get("/swarm").acting_as(&owner).await.assert_ok();
    }
    queue.assert_pushed_times::<SyncSwarm>(1);

    Ok(())
}

#[laravel::test]
async fn a_manual_refresh_queues_one_sync_for_the_users_own_servers_only(app: Application) -> laravel::Result<()> {
    let (owner, stranger) = owner_and_stranger().await?;
    let mine = offline_server(&owner).await?;
    let theirs = offline_server(&stranger).await?;
    let queue = laravel::queue::fake();

    for _ in 0..3 {
        app.post("/swarm/syncs")
            .acting_as(&owner)
            .json(json!({ "server_ids": [mine.id, theirs.id] }))
            .await
            .assert_status(202);
    }

    queue.assert_pushed_times::<SyncSwarm>(1);

    Ok(())
}
