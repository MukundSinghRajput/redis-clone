use thiserror::Error;

#[derive(Debug, Error, Clone, PartialEq)]
pub enum RespError {
    #[error("Incomplete data: expected {expected} more bytes")]
    Incomplete { expected: usize },

    #[error("Invalid RESP type marker: {0}")]
    InvalidType(char),

    #[error("Invalid UTF-8 sequence")]
    InvalidUtf8,

    #[error("Invalid integer format: {0}")]
    InvalidInteger(String),

    #[error("Invalid array length")]
    InvalidArrayLength,

    #[error("Invalid bulk string length")]
    InvalidBulkStringLength,

    #[error("Protocol error: {0}")]
    Protocol(String),

    #[error("Unknown command: {0}")]
    UnknownCommand(String),

    #[error("Wrong number of arguments for '{command}' command")]
    WrongArgCount { command: String },
}

pub type Result<T> = std::result::Result<T, RespError>;
