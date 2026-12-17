use oxos::docker::DockerCli;
use oxos::docker::core::types::{NodeAvailability, NodeRole, SwarmRole};
use oxos::docker::handles::swarm::SwarmJoinTokenBuilder;
use oxos::exec::script::IntoCommand;

fn cli() -> DockerCli {
    DockerCli::new_local()
}

#[test]
fn swarm_init_sets_advertise_and_listen_addresses() {
    let cli = cli();
    let init = cli
        .swarm()
        .init()
        .advertise_addr("10.0.0.5")
        .listen_addr("0.0.0.0:2377");
    assert_eq!(
        init.build_str(),
        "docker swarm init --advertise-addr 10.0.0.5 --listen-addr 0.0.0.0:2377"
    );
}

#[test]
fn swarm_leave_force_is_optional() {
    let cli = cli();
    assert_eq!(cli.swarm().leave().build_str(), "docker swarm leave");
    assert_eq!(cli.swarm().leave().force().build_str(), "docker swarm leave --force");
}

#[test]
fn join_token_args_read_or_rotate_by_role() {
    assert_eq!(
        SwarmJoinTokenBuilder::args(SwarmRole::Worker, false),
        ["swarm", "join-token", "--quiet", "worker"]
    );
    assert_eq!(
        SwarmJoinTokenBuilder::args(SwarmRole::Manager, true),
        ["swarm", "join-token", "--rotate", "--quiet", "manager"]
    );
}

#[test]
fn node_update_carries_role_availability_and_labels() {
    let cli = cli();
    let update = cli
        .nodes()
        .update("abc123")
        .role(NodeRole::Manager)
        .availability(NodeAvailability::Drain)
        .label("zone", "eu")
        .remove_label("old");
    assert_eq!(
        update.build_str(),
        "docker node update --role manager --availability drain --label-add zone=eu --label-rm old abc123"
    );
}

#[test]
fn node_remove_force_is_optional() {
    let cli = cli();
    assert_eq!(cli.nodes().remove("abc").build_str(), "docker node rm abc");
    assert_eq!(
        cli.nodes().remove("abc").force().build_str(),
        "docker node rm --force abc"
    );
}

#[test]
fn service_update_emits_rollout_placement_and_network_flags_in_order() {
    use oxos::docker::handles::services::{FailureAction, UpdateOrder};
    let cli = cli();
    let update = cli
        .services()
        .update("svc_app")
        .update_order(UpdateOrder::StartFirst)
        .update_failure_action(FailureAction::Rollback)
        .rollback_order(UpdateOrder::StopFirst)
        .constraint_add("node.role==worker")
        .network_add("openoxide-swarm")
        .with_registry_auth()
        .detach();
    assert_eq!(
        update.build_str(),
        "docker service update --update-order start-first --update-failure-action rollback --rollback-order stop-first --constraint-add node.role==worker --network-add openoxide-swarm --with-registry-auth --detach svc_app"
    );
}

#[test]
fn service_update_keeps_hostile_values_as_single_arguments() {
    let cli = cli();
    let argv = cli
        .services()
        .update("x; rm -rf /")
        .constraint_add("node.role==a b")
        .argv();
    assert!(argv.contains(&"x; rm -rf /".to_string()), "{argv:?}");
    assert!(argv.contains(&"node.role==a b".to_string()), "{argv:?}");
    assert_eq!(argv.len(), 5, "{argv:?}");
}

#[test]
fn service_rollback_and_ps_flags() {
    let cli = cli();
    assert_eq!(
        cli.services().rollback("svc_app").detach().build_str(),
        "docker service rollback --detach svc_app"
    );
    assert_eq!(
        cli.services()
            .ps("svc_app")
            .no_trunc()
            .format("{{.ID}}|{{.Node}}")
            .build_str(),
        "docker service ps --no-trunc --format {{.ID}}|{{.Node}} svc_app"
    );
}

#[test]
fn service_inspect_reads_update_status_force_update_and_version() {
    let json = r#"{"ID":"a","Version":{"Index":42},"Spec":{"Name":"s","TaskTemplate":{"ForceUpdate":3}},
        "UpdateStatus":{"State":"rollback_completed","Message":"rolled back","StartedAt":"t0","CompletedAt":"t1"}}"#;
    let inspect: oxos::docker::ServiceInspect = serde_json::from_str(json).unwrap();
    assert_eq!(inspect.version.index, 42);
    assert_eq!(inspect.force_update(), 3);
    let status = inspect.update_status.unwrap();
    assert_eq!(status.state, "rollback_completed");
    assert_eq!(status.message, "rolled back");

    let plain: oxos::docker::ServiceInspect = serde_json::from_str(r#"{"ID":"a"}"#).unwrap();
    assert!(plain.update_status.is_none());
    assert_eq!(plain.force_update(), 0);
}
