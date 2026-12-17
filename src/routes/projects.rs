use laravel::http::middleware::LimitUploads;
use laravel::prelude::*;
use laravel::routing::resource;

use crate::http::handlers::{deployment_rollbacks, deployments, projects, templates};
use crate::routes::{analytics_sync_limit, backup_limit, backup_listing_limit, deploy_limit};

pub fn routes(route: &mut Router) {
    route.get("/templates", templates::index);
    route.get("/templates/{template_id}/files/{filename}", templates::show_file);
    route.get("/templates/{template_id}/logos/{filename}", templates::show_logo);

    resource!(projects);
    resource!(projects::environments).shallow();
    route.get(
        "/environments/{environment}/variables",
        projects::environment_variables::show,
    );
    route.patch(
        "/environments/{environment}/variables",
        projects::environment_variables::update,
    );
    resource!(projects::services).shallow();
    route.post(
        "/projects/{project}/services/template",
        projects::services::install_template,
    );

    route
        .post("/services/{service}/deploy", deployments::deploy)
        .middleware(deploy_limit());
    route.post("/deployments/{deployment}/cancel", deployments::cancel);
    route.delete("/deployments", deployments::destroy_many);
    route.delete("/deployments/{deployment}", deployments::destroy);
    route.get("/deployments/{deployment}/logs", deployments::logs);
    route
        .post("/deployments/{deployment}/rollbacks", deployment_rollbacks::store)
        .middleware(deploy_limit());
    route.post("/service-bulk-actions", projects::service_bulk_actions::store);
    route.delete("/service-bulk-actions", projects::service_bulk_actions::destroy);
    route.get("/services/{service}/swarm", projects::service_swarm::show);
    route.put("/services/{service}/swarm", projects::service_swarm::update);
    route.patch(
        "/services/{service}/swarm/{section}",
        projects::service_swarm::update_section,
    );
    route.get("/services/{service}/swarm/tasks", projects::service_swarm_tasks::index);
    route
        .post(
            "/services/{service}/swarm/rollbacks",
            projects::service_swarm_rollbacks::store,
        )
        .middleware(deploy_limit());
    route.post("/services/{service}/scalings", projects::service_scalings::store);
    route.post("/services/{service}/stop", projects::services::stop);
    route.post("/services/{service}/restart", projects::services::restart);
    route.get("/services/{service}/logs", projects::services::logs);
    route.get("/services/{service}/analytics", projects::service_analytics::show);
    route.patch("/services/{service}/analytics", projects::service_analytics::update);
    route
        .post("/services/{service}/analytics/syncs", projects::analytics_syncs::store)
        .middleware(analytics_sync_limit());
    route
        .post("/services/{service}/drop", projects::service_drops::store)
        .middleware(LimitUploads::megabytes(100));
    route.delete("/services/{service}/drop", projects::service_drops::destroy);
    route.post("/services/{service}/terminal", projects::services::terminal_open);
    route.get("/services/{service}/secrets", projects::services::secrets);
    route.post("/services/{service}/webhook/rotate", projects::services::rotate_webhook);
    route.delete("/services/{service}/deployments", projects::services::clear_deployments);

    route.post("/services/{service}/domains", projects::service_resources::store_domain);
    route.post(
        "/services/{service}/domains/validate",
        projects::service_domain_validations::store,
    );
    route.patch(
        "/service-domains/{service_domain}",
        projects::service_resources::update_domain,
    );
    route.delete(
        "/service-domains/{service_domain}",
        projects::service_resources::destroy_domain,
    );

    route.post("/services/{service}/ports", projects::service_resources::store_port);
    route.patch(
        "/service-ports/{service_port}",
        projects::service_resources::update_port,
    );
    route.delete(
        "/service-ports/{service_port}",
        projects::service_resources::destroy_port,
    );

    route.post("/services/{service}/mounts", projects::service_resources::store_mount);
    route.patch(
        "/service-mounts/{service_mount}",
        projects::service_resources::update_mount,
    );
    route.delete(
        "/service-mounts/{service_mount}",
        projects::service_resources::destroy_mount,
    );

    route.post(
        "/services/{service}/security",
        projects::service_resources::store_security,
    );
    route.patch(
        "/service-security/{service_security}",
        projects::service_resources::update_security,
    );
    route.delete(
        "/service-security/{service_security}",
        projects::service_resources::destroy_security,
    );
    route.post(
        "/services/{service}/redirects",
        projects::service_resources::store_redirect,
    );
    route.patch(
        "/service-redirects/{service_redirect}",
        projects::service_resources::update_redirect,
    );
    route.delete(
        "/service-redirects/{service_redirect}",
        projects::service_resources::destroy_redirect,
    );

    route.post("/services/{service}/backups", projects::service_resources::store_backup);
    route.patch(
        "/service-backups/{service_backup}/enabled",
        projects::service_resources::update_backup_enabled,
    );
    route
        .post(
            "/service-backups/{service_backup}/run",
            projects::service_resources::run_backup,
        )
        .middleware(backup_limit());
    route
        .post(
            "/service-backups/{service_backup}/restores",
            projects::backup_restores::store,
        )
        .middleware(backup_limit());
    route
        .get(
            "/service-backups/{service_backup}/objects",
            projects::backup_objects::index,
        )
        .middleware(backup_listing_limit());
    route.patch(
        "/service-backups/{service_backup}",
        projects::service_resources::update_backup,
    );
    route.delete(
        "/service-backups/{service_backup}",
        projects::service_resources::destroy_backup,
    );

    route.post(
        "/services/{service}/schedules",
        projects::service_resources::store_schedule,
    );
    route.patch(
        "/services/{service}/schedules/{schedule}/enabled",
        projects::service_resources::update_schedule_enabled,
    );
    route.post(
        "/services/{service}/schedules/{schedule}/run",
        projects::service_resources::run_schedule,
    );
    route.patch(
        "/services/{service}/schedules/{schedule}",
        projects::service_resources::update_schedule,
    );
    route.delete(
        "/services/{service}/schedules/{schedule}",
        projects::service_resources::destroy_schedule,
    );

    resource!(deployments::{index, show});
}
