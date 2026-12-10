use super::*;

#[test]
fn mysqldump_backup_shape() {
    let cmd = MysqldumpBuilder::new()
        .default_character_set("utf8mb4")
        .username("root")
        .single_transaction()
        .no_tablespaces()
        .routines()
        .quick()
        .database("orders")
        .build_str();
    assert_eq!(
        cmd,
        "mysqldump '--default-character-set=utf8mb4' '-u' 'root' '--single-transaction' '--no-tablespaces' '--routines' '--quick' 'orders'"
    );
}

#[test]
fn password_token_quote_is_escape_safe() {
    // Gate G3: a `'` in the password must not break out of its token.
    let cmd = MysqlAdminBuilder::new().password("a'b").ping().build_str();
    assert_eq!(cmd, "mysqladmin '--password=a'\\''b' 'ping'");
}
