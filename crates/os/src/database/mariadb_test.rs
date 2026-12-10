use super::*;

#[test]
fn mariadb_dump_shape() {
    let cmd = MariadbDumpBuilder::new()
        .username("app")
        .single_transaction()
        .routines()
        .quick()
        .databases("orders")
        .build_str();
    assert_eq!(
        cmd,
        "mariadb-dump '--user=app' '--single-transaction' '--routines' '--quick' '--databases' 'orders'"
    );
}

#[test]
fn admin_ping_shape() {
    let cmd = MariadbAdminBuilder::new().username("app").ping().build_str();
    assert_eq!(cmd, "mariadb-admin '--user=app' 'ping'");
}
