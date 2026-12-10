use super::FirewallBackend;
use crate::OsCli;
use crate::exec::script::IntoCommand;
use crate::exec::{CommandExecutor, LocalExecutor};

#[test]
fn firewall_actions_build_typed_commands() {
    let executor = CommandExecutor::Local(LocalExecutor::new());
    let os = OsCli::new(&executor);
    assert_eq!(
        os.firewall().rules().numbered().verbose().build_str(),
        "ufw status numbered verbose"
    );
    assert_eq!(
        os.firewall().inspect(FirewallBackend::Firewalld).build_str(),
        "firewall-cmd --list-all"
    );
}
