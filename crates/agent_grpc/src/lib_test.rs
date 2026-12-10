#[test]
fn tunnel_hello_round_trips() {
    let line = super::tunnel_hello("abc", "7.secret");
    assert_eq!(super::parse_tunnel_hello(&line), Some(("abc", "7.secret")));
    assert_eq!(super::parse_tunnel_hello("GET / HTTP/1.1"), None);
    assert_eq!(super::parse_tunnel_hello("OXIDE-TUNNEL/1 only-instance"), None);
}

use super::v1::*;
use prost::Message;

#[test]
fn module_chunk_round_trips() {
    let chunk = ModuleChunk {
        name: "monitor".into(),
        version: "1".into(),
        sha256: "ab".into(),
        total_size: 3,
        data: vec![1, 2, 3],
        activate: true,
    };
    let back = ModuleChunk::decode(chunk.encode_to_vec().as_slice()).unwrap();
    assert_eq!(chunk, back);
}

#[test]
fn shell_open_golden_bytes() {
    let msg = ShellMessage {
        payload: Some(shell_message::Payload::Input(ShellInput { data: b"ls".to_vec() })),
    };
    // field 2 (input) len 4 { field 1 (data) len 2 "ls" }
    assert_eq!(msg.encode_to_vec(), vec![0x12, 0x04, 0x0a, 0x02, b'l', b's']);
}

#[test]
fn unknown_fields_are_ignored() {
    let mut bytes = RunModuleRequest {
        module: "m".into(),
        ..Default::default()
    }
    .encode_to_vec();
    bytes.extend_from_slice(&[0xf8, 0x07, 0x01]); // field 127 varint
    assert_eq!(RunModuleRequest::decode(bytes.as_slice()).unwrap().module, "m");
}
