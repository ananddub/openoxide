use super::*;
use std::net::TcpListener;

fn serve_once(reply: &'static [u8]) -> (String, std::thread::JoinHandle<String>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    let t = std::thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        let mut buf = [0u8; 4096];
        let n = s.read(&mut buf).unwrap();
        s.write_all(reply).unwrap();
        String::from_utf8_lossy(&buf[..n]).into_owned()
    });
    (addr, t)
}

fn req(host: &str, path: &str) -> HttpRequest {
    serde_json::from_value(serde_json::json!({"host": host, "path": path})).unwrap()
}

#[test]
fn decodes_chunked_and_plain_bodies() {
    let (addr, t) =
        serve_once(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n");
    let out = request_buffered(
        &Policy::default(),
        &req(&addr, "/x"),
        Instant::now() + Duration::from_secs(5),
        &|| false,
    )
    .unwrap();
    assert_eq!(
        (out["status"].as_u64(), out["body"].as_str()),
        (Some(200), Some("abcde"))
    );
    assert!(t.join().unwrap().starts_with("GET /x HTTP/1.1"));

    let (addr, _t) = serve_once(b"HTTP/1.1 404 Not Found\r\nContent-Length: 4\r\n\r\nnope");
    let out = request_buffered(
        &Policy::default(),
        &req(&addr, "/"),
        Instant::now() + Duration::from_secs(5),
        &|| false,
    )
    .unwrap();
    assert_eq!(
        (out["status"].as_u64(), out["body"].as_str()),
        (Some(404), Some("nope"))
    );
}

#[test]
fn rejects_foreign_sockets_and_non_loopback_hosts() {
    let policy = Policy::default();
    let far = Instant::now() + Duration::from_secs(1);
    let sock: HttpRequest = serde_json::from_value(serde_json::json!({"socket":"/etc/passwd","path":"/"})).unwrap();
    assert!(
        request_buffered(&policy, &sock, far, &|| false)
            .unwrap_err()
            .contains("allow-listed")
    );
    let r = req("8.8.8.8:80", "/");
    assert!(request_buffered(&policy, &r, far, &|| false).is_err());
    let r = req("127.0.0.1:1", "/ bad");
    assert!(
        request_buffered(&policy, &r, far, &|| false)
            .unwrap_err()
            .contains("path")
    );
}
