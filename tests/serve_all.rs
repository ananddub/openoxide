use laravel::Application;
use laravel::testing::prelude::*;

#[laravel::test]
async fn serve_all_is_registered_and_needs_the_real_binary(app: Application) -> laravel::Result<()> {
    app.command("serve:all")
        .await
        .assert_failed()
        .assert_error_output_contains("requires the application's binary");
    Ok(())
}
