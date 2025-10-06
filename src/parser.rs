use crate::error::{RespError, Result};
use crate::types::RespValue;

/// High-performance RESP protocol parser with zero-copy parsing where possible
pub struct RespParser;

impl RespParser {
    /// Parse a complete RESP value from the buffer
    /// Returns the parsed value and number of bytes consumed
    pub fn parse(buffer: &[u8]) -> Result<(RespValue, usize)> {
        if buffer.is_empty() {
            return Err(RespError::Incomplete { expected: 1 });
        }

        match buffer[0] as char {
            '+' => Self::parse_simple_string(buffer),
            '-' => Self::parse_error(buffer),
            ':' => Self::parse_integer(buffer),
            '$' => Self::parse_bulk_string(buffer),
            '*' => Self::parse_array(buffer),
            c => Err(RespError::InvalidType(c)),
        }
    }

    /// Parse simple string: +OK\r\n
    fn parse_simple_string(buffer: &[u8]) -> Result<(RespValue, usize)> {
        let (line, consumed) = Self::read_line(&buffer[1..])?;
        let s = String::from_utf8(line.to_vec()).map_err(|_| RespError::InvalidUtf8)?;
        Ok((RespValue::SimpleString(s), consumed + 1))
    }

    /// Parse error: -Error message\r\n
    fn parse_error(buffer: &[u8]) -> Result<(RespValue, usize)> {
        let (line, consumed) = Self::read_line(&buffer[1..])?;
        let s = String::from_utf8(line.to_vec()).map_err(|_| RespError::InvalidUtf8)?;
        Ok((RespValue::Error(s), consumed + 1))
    }

    /// Parse integer: :1000\r\n
    fn parse_integer(buffer: &[u8]) -> Result<(RespValue, usize)> {
        let (line, consumed) = Self::read_line(&buffer[1..])?;
        let s = String::from_utf8(line.to_vec()).map_err(|_| RespError::InvalidUtf8)?;
        let num = s.parse::<i64>().map_err(|_| RespError::InvalidInteger(s))?;
        Ok((RespValue::Integer(num), consumed + 1))
    }

    /// Parse bulk string: $6\r\nfoobar\r\n or $-1\r\n (null)
    fn parse_bulk_string(buffer: &[u8]) -> Result<(RespValue, usize)> {
        let (len_line, mut consumed) = Self::read_line(&buffer[1..])?;
        consumed += 1; // Account for '$'

        let len_str = String::from_utf8(len_line.to_vec()).map_err(|_| RespError::InvalidUtf8)?;
        let len = len_str
            .parse::<i64>()
            .map_err(|_| RespError::InvalidBulkStringLength)?;

        // Null bulk string
        if len == -1 {
            return Ok((RespValue::BulkString(None), consumed));
        }

        if len < 0 {
            return Err(RespError::InvalidBulkStringLength);
        }

        let len = len as usize;

        // Check if we have enough data
        if buffer.len() < consumed + len + 2 {
            return Err(RespError::Incomplete {
                expected: consumed + len + 2 - buffer.len(),
            });
        }

        let data = buffer[consumed..consumed + len].to_vec();
        consumed += len;

        // Verify CRLF terminator
        if buffer[consumed..].len() < 2
            || buffer[consumed] != b'\r'
            || buffer[consumed + 1] != b'\n'
        {
            return Err(RespError::Protocol("Missing CRLF after bulk string".into()));
        }
        consumed += 2;

        Ok((RespValue::BulkString(Some(data)), consumed))
    }

    /// Parse array: *2\r\n$3\r\nfoo\r\n$3\r\nbar\r\n or *-1\r\n (null)
    fn parse_array(buffer: &[u8]) -> Result<(RespValue, usize)> {
        let (len_line, mut consumed) = Self::read_line(&buffer[1..])?;
        consumed += 1; // Account for '*'

        let len_str = String::from_utf8(len_line.to_vec()).map_err(|_| RespError::InvalidUtf8)?;
        let len = len_str
            .parse::<i64>()
            .map_err(|_| RespError::InvalidArrayLength)?;

        // Null array
        if len == -1 {
            return Ok((RespValue::Array(None), consumed));
        }

        if len < 0 {
            return Err(RespError::InvalidArrayLength);
        }

        let mut elements = Vec::with_capacity(len as usize);

        for _ in 0..len {
            let (element, element_size) = Self::parse(&buffer[consumed..])?;
            elements.push(element);
            consumed += element_size;
        }

        Ok((RespValue::Array(Some(elements)), consumed))
    }

    /// Read a line terminated by \r\n
    /// Returns the line (without \r\n) and total bytes consumed (including \r\n)
    fn read_line(buffer: &[u8]) -> Result<(&[u8], usize)> {
        for i in 0..buffer.len().saturating_sub(1) {
            if buffer[i] == b'\r' && buffer[i + 1] == b'\n' {
                return Ok((&buffer[..i], i + 2));
            }
        }
        Err(RespError::Incomplete { expected: 2 })
    }
}
