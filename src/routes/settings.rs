use laravel::prelude::*;

use crate::http::handlers::{
    account_sessions, api_tokens, notification_reads, notifications, panel_backup_runs, panel_backups, panel_swarm,
    settings, system_update_checks, system_updates,
};
use crate::routes::backup_limit;

pub fn routes(route: &mut Router) {
    route.get("/settings", settings::show);
    route.get("/account", settings::show);
    route.get("/audit-logs", settings::audit_logs);
    route.patch("/settings/profile", settings::update_profile);
    route.patch("/settings/password", settings::update_password);
    route.get("/settings/sessions", account_sessions::index);
    route.delete("/settings/sessions/{key}", account_sessions::destroy);
    route.delete("/settings/sessions", account_sessions::destroy_others);
    route.get("/settings/audit/export", settings::export_audit);
    route.get("/settings/panel-backup", panel_backups::show);
    route.put("/settings/panel-backup", panel_backups::update);
    route
        .post("/settings/panel-backup/runs", panel_backup_runs::store)
        .middleware(backup_limit());
    route.get("/settings/api-tokens", api_tokens::index);
    route.post("/settings/api-tokens", api_tokens::store);
    route.delete("/settings/api-tokens/{id}", api_tokens::destroy);
    route.get("/settings/panel-swarm", panel_swarm::show);
    route.get("/system/updates", system_updates::index);
    route.post("/system/updates", system_updates::store);
    route.post("/system/update-checks", system_update_checks::store);
    route.get("/notifications", notifications::index);
    route.post("/notification-reads", notification_reads::store);
    route.patch("/notifications/{id}/read", notification_reads::update);
}
