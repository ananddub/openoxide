use super::*;

#[test]
fn bgsave_shape() {
    assert_eq!(RedisCliBuilder::new().bgsave().build_str(), "redis-cli 'BGSAVE'");
}

#[test]
fn auth_password_quoted() {
    let cmd = RedisCliBuilder::new()
        .password("s'ecr et")
        .no_auth_warning()
        .ping()
        .build_str();
    assert_eq!(cmd, "redis-cli '-a' 's'\\''ecr et' '--no-auth-warning' 'PING'");
}
