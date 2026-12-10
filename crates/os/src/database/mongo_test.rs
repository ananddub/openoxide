use super::*;

#[test]
fn mongodump_stream_shape() {
    let cmd = MongodumpBuilder::new()
        .database("orders")
        .username("admin")
        .archive()
        .authentication_database("admin")
        .gzip()
        .build_str();
    assert_eq!(
        cmd,
        "mongodump '-d' 'orders' '-u' 'admin' '--archive' '--authenticationDatabase' 'admin' '--gzip'"
    );
}

#[test]
fn eval_script_is_one_quoted_token() {
    // The JS body contains `{}`, `(`, `)` — all must stay inert.
    let cmd = MongoshBuilder::new()
        .quiet()
        .eval_script("db.runCommand({ping:1}).ok")
        .build_str();
    assert_eq!(cmd, "mongosh '--quiet' '--eval' 'db.runCommand({ping:1}).ok'");
}
