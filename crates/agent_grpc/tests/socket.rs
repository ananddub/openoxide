//! Tunnel sockets are built outside tonic, so their keepalive options are set by hand.

use socket2::SockRef;
use tokio::net::{TcpListener, TcpStream};

#[tokio::test]
async fn tuned_sockets_send_keepalive_probes_and_disable_nagle() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = TcpStream::connect(listener.local_addr().unwrap()).await.unwrap();
    let (accepted, _) = listener.accept().await.unwrap();

    for stream in [&client, &accepted] {
        agent_grpc::tune_tcp(stream);
        let socket = SockRef::from(stream);
        assert!(socket.keepalive().unwrap(), "SO_KEEPALIVE");
        assert_eq!(socket.tcp_keepalive_time().unwrap(), agent_grpc::TCP_KEEPALIVE);
        assert!(stream.nodelay().unwrap(), "TCP_NODELAY");
    }
}
