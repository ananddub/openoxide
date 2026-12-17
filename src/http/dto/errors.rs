use laravel::errors::Errors;
use laravel::http::StatusCode;
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde::Serialize;
use serde_json::{Value, json};

/// The body every JSON endpoint answers a failure with.
#[derive(Debug, Serialize)]
pub struct ApiError {
    pub code: &'static str,
    pub message: String,
    /// The shape Inertia's `useHttp` hands to `onError`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub errors: Option<Value>,
}

impl ApiError {
    pub fn response(status: StatusCode, code: &'static str, message: impl Into<String>) -> laravel::Error {
        let message = message.into();
        let errors = Some(json!({ "error": [message] }));

        laravel::Error::new(status, Self { code, message, errors })
    }

    /// A 422 whose `errors` are keyed by field path, for forms that show each on its own input.
    pub fn fields(message: impl Into<String>, errors: Value) -> laravel::Error {
        laravel::Error::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            Self {
                code: "invalid_input",
                message: message.into(),
                errors: Some(errors),
            },
        )
    }

    pub fn not_found() -> laravel::Error {
        Self::response(StatusCode::NOT_FOUND, "not_found", "Not Found")
    }

    pub fn register(errors: &mut Errors) {
        errors.render(|error: &Self, _request, status| Some((status, Json(error)).into_response()));

        // Failed validation takes the same shape under `/api`...
        errors.render(|invalid: &InvalidInput, request, status| {
            request.uri().path().starts_with("/api/").then(|| {
                let body = json!({ "code": "invalid_input", "message": invalid.to_string(), "errors": invalid });
                (status, Json(body)).into_response()
            })
        });
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ApiError {}
