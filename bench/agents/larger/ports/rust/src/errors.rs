//! Exit codes and the one error type used to leave a command early.

pub const EXIT_OK: i32 = 0;
pub const EXIT_PARTIAL: i32 = 1;
pub const EXIT_USAGE: i32 = 2;
pub const EXIT_STATE: i32 = 3;
pub const EXIT_AUTH: i32 = 4;
pub const EXIT_BUSY: i32 = 5;

/// An error that ends the command with a given exit code.
#[derive(Debug)]
pub struct AppError {
    pub code: i32,
    pub message: String,
}

impl AppError {
    pub fn new(code: i32, message: impl Into<String>) -> Self {
        AppError {
            code,
            message: message.into(),
        }
    }
}

/// Errors of the standard library, such as a failed write, end the command with exit code 1.
impl<E: std::error::Error> From<E> for AppError {
    fn from(error: E) -> Self {
        AppError::new(EXIT_PARTIAL, error.to_string())
    }
}

pub fn usage_error(message: impl Into<String>) -> AppError {
    AppError::new(EXIT_USAGE, message)
}

pub fn config_error(message: impl AsRef<str>) -> AppError {
    AppError::new(EXIT_USAGE, format!("configuration: {}", message.as_ref()))
}

pub fn state_error(message: impl AsRef<str>) -> AppError {
    AppError::new(EXIT_STATE, format!("corrupt state: {}", message.as_ref()))
}

pub fn auth_error(message: impl Into<String>) -> AppError {
    AppError::new(EXIT_AUTH, message)
}

/// The order named is unknown or in the wrong state.
pub fn refused(message: impl Into<String>) -> AppError {
    AppError::new(EXIT_PARTIAL, message)
}
