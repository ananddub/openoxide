use super::*;

#[test]
fn authorization_url_encodes_all_user_values() {
    // reqwest is built with `rustls-no-provider`, so a Client panics unless the process
    // installs one; `main.rs` does that for the binary, a test has to do it itself.
    let _ = rustls::crypto::ring::default_provider().install_default();
    let config = OAuthConfig {
        base_url: "https://git.example.com/".into(),
        client_id: "client id".into(),
        client_secret: "secret".into(),
        redirect_uri: "https://panel/callback?source=git".into(),
        scopes: "read_user api".into(),
    };
    let info = OAuthClient::default().authorization_url(&config, "signed.state");
    assert!(info.url.starts_with("https://git.example.com/oauth/authorize?"));
    assert!(info.url.contains("client_id=client%20id"));
    assert!(info.url.contains("state=signed.state"));
}
