//! A redialed host replaces its stale link; tearing the stale session down must never unregister the live one.

use agent_grpc::AgentServiceClient;
use agent_grpc::client::{Bearer, Client};
use app::services::agent::AgentRegistry;
use app::services::agent::registry::GrpcConn;
use tokio::sync::oneshot;
use tonic::transport::Endpoint;

fn link() -> (GrpcConn, oneshot::Receiver<()>) {
    let channel = Endpoint::from_static("http://127.0.0.1:1").connect_lazy();
    let client: Client = AgentServiceClient::with_interceptor(channel, Bearer::new(None));
    let (replaced, signalled) = oneshot::channel();
    (GrpcConn { client, replaced }, signalled)
}

#[tokio::test]
async fn a_replaced_link_cannot_unregister_the_link_that_replaced_it() {
    let registry = AgentRegistry::default();
    let (old, old_replaced) = link();
    let (new, mut new_replaced) = link();

    let first = registry.register_grpc(7, old);
    let second = registry.register_grpc(7, new);
    assert_ne!(first, second);
    old_replaced.await.expect("the stale link is told it was replaced");
    assert!(new_replaced.try_recv().is_err(), "the new link is not told anything");

    // The stale session finishes after the redial and must not tear down the live link.
    assert!(!registry.remove_grpc(7, first));
    assert!(registry.is_connected(7));
    assert!(registry.grpc_client(7).is_some());

    assert!(registry.remove_grpc(7, second));
    assert!(!registry.is_connected(7));
}
