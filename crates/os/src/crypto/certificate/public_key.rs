use crate::exec::{CommandExecutor, ExecResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PublicKeySource {
    Certificate,
    PrivateKey,
}

/// Extracts the public key of a PEM piped through stdin, so no certificate or key touches the disk.
pub(crate) struct PublicKeyBuilder<'a> {
    executor: &'a CommandExecutor,
    source: PublicKeySource,
    pem: &'a str,
}

impl<'a> PublicKeyBuilder<'a> {
    pub(crate) fn new(executor: &'a CommandExecutor, source: PublicKeySource, pem: &'a str) -> Self {
        Self { executor, source, pem }
    }

    pub(crate) async fn run(self) -> ExecResult<String> {
        let args: &[&str] = match self.source {
            PublicKeySource::Certificate => &["x509", "-pubkey", "-noout"],
            PublicKeySource::PrivateKey => &["pkey", "-pubout"],
        };
        Ok(self.executor.run_with_stdin("openssl", args, self.pem).await?.stdout)
    }
}
