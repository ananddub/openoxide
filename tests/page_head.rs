use laravel::testing::prelude::*;

#[laravel::test]
async fn pages_describe_the_app_to_search_engines(app: Application) {
    let response = app.get("/login").await;

    response.assert_ok();
    assert!(response.text().contains("name=\"description\""));
}
