use super::*;
use crate::exec::script::IntoCommand;

struct Fake;
impl IntoCommand for Fake {
    fn build_str(&self) -> String {
        build_command("tool", &["a'b".into(), "-x".into()])
    }
}

#[test]
fn every_token_is_single_quoted_and_escape_safe() {
    assert_eq!(Fake.build_str(), "tool 'a'\\''b' '-x'");
}
