use crate::exec::CommandExecutor;

pub mod nvidia;

pub use nvidia::{
    ContainerRuntime, NvidiaConfigureBuilder, NvidiaGpuBuilder, NvidiaQueryBuilder, NvidiaQueryField, NvidiaQueryFormat,
};

pub struct GpuCli<'a> {
    pub(crate) executor: &'a CommandExecutor,
}

impl<'a> GpuCli<'a> {
    pub fn nvidia(&self) -> NvidiaGpuBuilder<'a> {
        NvidiaGpuBuilder::new(self.executor)
    }
}

#[cfg(test)]
#[path = "mod_test.rs"]
mod tests;
