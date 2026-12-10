use super::DigBuilder;
use crate::dns::{DigPort, DigRecordType, DigTimeout, DigTransport, DigTries, DnsName};
use crate::exec::{CommandExecutor, LocalExecutor};
use std::net::{IpAddr, Ipv4Addr};

#[test]
fn builds_typed_query_arguments() {
    let executor = CommandExecutor::Local(LocalExecutor::new());
    let args = DigBuilder::new(&executor, DnsName::new("pi.openoxide.internal").unwrap())
        .server(IpAddr::V4(Ipv4Addr::new(10, 91, 0, 1)))
        .port(DigPort::new(5353).unwrap())
        .record_type(DigRecordType::Aaaa)
        .transport(DigTransport::Tcp)
        .short(true)
        .show_command(false)
        .timeout(DigTimeout::new(2).unwrap())
        .tries(DigTries::new(1).unwrap())
        .arguments()
        .unwrap();
    assert_eq!(
        args,
        vec![
            "@10.91.0.1",
            "-p5353",
            "+time=2",
            "+tries=1",
            "+recurse",
            "+tcp",
            "+short",
            "+nocmd",
            "+ttlid",
            "pi.openoxide.internal",
            "AAAA",
            "IN"
        ]
    );
}
