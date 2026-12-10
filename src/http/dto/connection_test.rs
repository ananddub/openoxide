use serde::Serialize;

/// What every "test connection" endpoint answers with.
#[derive(Serialize)]
pub struct ConnectionTest {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl ConnectionTest {
    pub fn passed(message: impl Into<String>) -> Self {
        Self {
            ok: true,
            message: Some(message.into()),
        }
    }

    pub fn failed(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            message: Some(message.into()),
        }
    }

    /// The value saved in a `last_test_status` column.
    pub fn status(&self) -> String {
        if self.ok { "succeeded" } else { "failed" }.to_string()
    }
}

impl From<Result<String, String>> for ConnectionTest {
    fn from(outcome: Result<String, String>) -> Self {
        match outcome {
            Ok(message) => Self::passed(message),
            Err(message) => Self::failed(message),
        }
    }
}
