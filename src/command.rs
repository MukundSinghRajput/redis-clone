use crate::error::{RespError, Result};
use crate::types::RespValue;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Redis command representation
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Ping(Option<String>),
    Echo(String),
    Get(String),
    Del(String),
    Set {
        key: String,
        value: Vec<u8>,
        expiry: Option<Duration>,
    },
}

impl Command {
    /// Parse a RESP array into a Redis command
    pub fn from_resp(value: RespValue) -> Result<Self> {
        let array = value
            .as_array()
            .ok_or_else(|| RespError::Protocol("Command must be an array".into()))?;

        if array.is_empty() {
            return Err(RespError::Protocol("Empty command array".into()));
        }

        let cmd_name = array[0]
            .as_string()
            .ok_or_else(|| RespError::Protocol("Command name must be a string".into()))?
            .to_uppercase();

        match cmd_name.as_str() {
            "PING" => Self::parse_ping(&array[1..]),
            "ECHO" => Self::parse_echo(&array[1..]),
            "GET" => Self::parse_get(&array[1..]),
            "SET" => Self::parse_set(&array[1..]),
            "DEL" => Self::parse_del(&array[1..]),
            _ => Err(RespError::UnknownCommand(cmd_name)),
        }
    }

    fn parse_ping(args: &[RespValue]) -> Result<Self> {
        match args.len() {
            0 => Ok(Command::Ping(None)),
            1 => {
                let msg = args[0]
                    .as_string()
                    .ok_or_else(|| RespError::Protocol("PING argument must be a string".into()))?;
                Ok(Command::Ping(Some(msg)))
            }
            _ => Err(RespError::WrongArgCount {
                command: "PING".into(),
            }),
        }
    }

    fn parse_echo(args: &[RespValue]) -> Result<Self> {
        if args.len() != 1 {
            return Err(RespError::WrongArgCount {
                command: "ECHO".into(),
            });
        }

        let message = args[0]
            .as_string()
            .ok_or_else(|| RespError::Protocol("ECHO argument must be a string".into()))?;

        Ok(Command::Echo(message))
    }

    fn parse_get(args: &[RespValue]) -> Result<Self> {
        if args.len() != 1 {
            return Err(RespError::WrongArgCount {
                command: "GET".into(),
            });
        }

        let key = args[0]
            .as_string()
            .ok_or_else(|| RespError::Protocol("GET key must be a string".into()))?;

        Ok(Command::Get(key))
    }

    fn parse_del(args: &[RespValue]) -> Result<Self> {
        if args.len() != 1 {
            return Err(RespError::WrongArgCount {
                command: "DEL".into(),
            });
        }

        let key = args[0]
            .as_string()
            .ok_or_else(|| RespError::Protocol("DEL key must be a string".into()))?;

        Ok(Command::Del(key))
    }

    fn parse_set(args: &[RespValue]) -> Result<Self> {
        if args.len() < 2 {
            return Err(RespError::WrongArgCount {
                command: "SET".into(),
            });
        }

        let key = args[0]
            .as_string()
            .ok_or_else(|| RespError::Protocol("SET key must be a string".into()))?;

        let value = match &args[1] {
            RespValue::BulkString(Some(data)) => data.clone(),
            RespValue::SimpleString(s) => s.as_bytes().to_vec(),
            _ => return Err(RespError::Protocol("SET value must be a string".into())),
        };

        // Parse optional expiry arguments
        let mut expiry: Option<Duration> = None;
        let mut i = 2;

        while i < args.len() {
            let option = args[i]
                .as_string()
                .ok_or_else(|| RespError::Protocol("Invalid SET option".into()))?
                .to_uppercase();

            match option.as_str() {
                "EX" => {
                    i += 1;
                    if i >= args.len() {
                        return Err(RespError::Protocol("EX requires a value".into()));
                    }
                    let seconds_str = args[i]
                        .as_string()
                        .ok_or_else(|| RespError::Protocol("EX value must be an integer".into()))?;
                    let seconds: u64 = seconds_str.parse().map_err(|_| {
                        RespError::Protocol("EX value must be a valid integer".into())
                    })?;
                    expiry = Some(Duration::from_secs(seconds));
                    i += 1;
                }
                "PX" => {
                    i += 1;
                    if i >= args.len() {
                        return Err(RespError::Protocol("PX requires a value".into()));
                    }
                    let millis_str = args[i]
                        .as_string()
                        .ok_or_else(|| RespError::Protocol("PX value must be an integer".into()))?;
                    let millis: u64 = millis_str.parse().map_err(|_| {
                        RespError::Protocol("PX value must be a valid integer".into())
                    })?;
                    expiry = Some(Duration::from_millis(millis));
                    i += 1;
                }
                _ => {
                    return Err(RespError::Protocol(format!(
                        "Unknown SET option: {}",
                        option
                    )));
                }
            }
        }

        Ok(Command::Set { key, value, expiry })
    }
}

/// Storage entry with optional expiration time
#[derive(Debug, Clone)]
struct StorageEntry {
    value: Vec<u8>,
    expires_at: Option<Instant>,
}

/// In-memory storage engine for Redis commands
pub struct CommandExecutor {
    storage: HashMap<String, StorageEntry>,
}

impl CommandExecutor {
    pub fn new() -> Self {
        Self {
            storage: HashMap::new(),
        }
    }

    /// Check if a key has expired and remove it if so
    fn is_expired(&mut self, key: &str) -> bool {
        if let Some(entry) = self.storage.get(key) {
            if let Some(expires_at) = entry.expires_at {
                if Instant::now() >= expires_at {
                    self.storage.remove(key);
                    return true;
                }
            }
        }
        false
    }

    /// Execute a parsed command and return the RESP response
    pub fn execute(&mut self, command: Command) -> RespValue {
        match command {
            Command::Ping(msg) => match msg {
                Some(m) => RespValue::BulkString(Some(m.into_bytes())),
                None => RespValue::SimpleString("PONG".into()),
            },

            Command::Echo(message) => RespValue::BulkString(Some(message.into_bytes())),

            Command::Get(key) => {
                // Passive expiration
                if self.is_expired(&key) {
                    return RespValue::BulkString(None);
                }

                match self.storage.get(&key) {
                    Some(entry) => RespValue::BulkString(Some(entry.value.clone())),
                    None => RespValue::BulkString(None),
                }
            }

            Command::Set { key, value, expiry } => {
                let expires_at = expiry.map(|duration| Instant::now() + duration);

                self.storage.insert(key, StorageEntry { value, expires_at });

                RespValue::SimpleString("OK".into())
            }

            Command::Del(key) => match self.storage.remove(&key) {
                Some(_) => RespValue::Integer(1),
                None => RespValue::Integer(0),
            },
        }
    }
}
