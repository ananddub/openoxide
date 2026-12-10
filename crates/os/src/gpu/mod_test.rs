use super::{ContainerRuntime, NvidiaQueryField, NvidiaQueryFormat};
use crate::OsCli;
use crate::exec::script::IntoCommand;
use crate::exec::{CommandExecutor, LocalExecutor};

#[test]
fn nvidia_actions_build_commands() {
    let executor = CommandExecutor::Local(LocalExecutor::new());
    let os = OsCli::new(&executor);

    assert_eq!(
        os.gpu()
            .nvidia()
            .query([NvidiaQueryField::Name, NvidiaQueryField::DriverVersion])
            .format(NvidiaQueryFormat::Csv)
            .without_header()
            .build_str(),
        "nvidia-smi '--query-gpu=name,driver_version' '--format=csv,noheader'"
    );
    assert_eq!(
        os.gpu()
            .nvidia()
            .configure()
            .runtime(ContainerRuntime::Docker)
            .build_str(),
        "nvidia-ctk 'runtime' 'configure' '--runtime=docker'"
    );
}
