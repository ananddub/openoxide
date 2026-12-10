use laravel::testing::prelude::*;

#[laravel::test]
async fn history_is_not_encrypted_over_plain_http(app: Application) {
    let response = app.get("/login").await;
    response.assert_ok();
    assert!(!response.text().contains("encryptHistory"));
}
