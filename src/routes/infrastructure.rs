use laravel::prelude::*;
use laravel::routing::resource;

use crate::http::handlers::servers::{
    agent, agent_commands, agent_upgrades, setup, swarm, swarm_join_tokens, swarm_joins, swarm_nodes,
};
use crate::http::handlers::{
    certificate_installations, certificate_regenerations, certificates, infra, proxy_modes, schedule_cancellations,
    schedule_runs, schedules, servers, ssh_keys, swarm_overview, swarm_syncs, tags,
};
use crate::http::middleware::terminal_proxy;
use crate::routes::{connection_test_limit, setup_limit};

pub fn routes(route: &mut Router) {
    resource!(tags);

    resource!(certificates);
    route.get("/certificates/{certificate}/renewals", certificates::renewals);
    route.post("/certificates/{certificate}/renewals", certificates::store_renewal);
    route.post(
        "/certificates/{certificate}/installations",
        certificate_installations::store,
    );
    route.post(
        "/certificates/{certificate}/regenerations",
        certificate_regenerations::store,
    );

    resource!(ssh_keys);
    route.post("/ssh-keys/generate", ssh_keys::generate);

    resource!(servers);
    route
        .post("/servers/test", servers::test_raw)
        .middleware(connection_test_limit());
    route
        .post("/servers/{server}/test", servers::test_connection)
        .middleware(connection_test_limit());
    route
        .post("/servers/{server}/setup", setup::store)
        .middleware(setup_limit());
    route.get("/servers/{server}/setup/stream", setup::show);
    route.post("/servers/{server}/terminal", servers::terminal_open);
    route.get("/ws/terminal", terminal_proxy);

    route.get("/swarm", swarm_overview::index);
    route.post("/swarm/syncs", swarm_syncs::store);
    route.get("/servers/{server}/swarm", swarm::show);
    route.post("/servers/{server}/swarm", swarm::store);
    route.delete("/servers/{server}/swarm", swarm::destroy);
    route.get("/servers/{server}/swarm/join-tokens", swarm_join_tokens::show);
    route.post("/servers/{server}/swarm/joins", swarm_joins::store);
    route.patch("/servers/{server}/swarm/nodes/{node}", swarm_nodes::update);
    route.delete("/servers/{server}/swarm/nodes/{node}", swarm_nodes::destroy);

    route.post("/servers/{server}/proxy/modes", proxy_modes::store);

    route.get("/servers/{server}/containers", servers::containers::index);
    route.get("/servers/{server}/agent", agent::show);
    route.post("/servers/{server}/agent/upgrades", agent_upgrades::store);
    route.delete("/servers/{server}/agent", agent::destroy);
    resource!(servers::schedules::{store});
    resource!(servers::agent_commands::{index, store, show}).shallow();
    route.get("/agent-commands/{agent_command}/output", agent_commands::output::show);

    resource!(schedules);
    route.patch("/schedules/{schedule}/enabled", schedules::update_enabled);
    route.post("/schedules/{schedule}/run", schedules::run_now);
    route.get("/schedules/{schedule}/runs", schedule_runs::index);
    route.post("/schedules/{schedule}/cancellations", schedule_cancellations::store);

    route.get("/infra", infra::index);
    route.get("/infra/servers/{server}/status", infra::status);
    route.get("/infra/servers/{server}/files", infra::files);
    route.post("/infra/servers/{server}/files", infra::new_files::store);
    route.get("/infra/servers/{server}/files/content", infra::file_content);
    route.put("/infra/servers/{server}/files/content", infra::update_file_content);
    route.delete("/infra/servers/{server}/files/content", infra::delete_file_content);
    route.post("/infra/servers/{server}/files/directories", infra::directories::store);
    route.post("/infra/servers/{server}/apply", infra::apply);
    route.patch("/infra/servers/{server}/config", infra::update_config);
    route.post("/infra/servers/{server}/start", infra::start);
    route.post("/infra/servers/{server}/stop", infra::stop);
    route.post("/infra/servers/{server}/restart", infra::restart);
    route.get("/infra/servers/{server}/logs", infra::logs);
}
