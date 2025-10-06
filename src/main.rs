#![allow(unused_imports)]
use std::sync::Arc;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::Mutex,
};

mod command;
mod error;
mod parser;
mod types;

use command::{Command, CommandExecutor};
use error::RespError;
use parser::RespParser;
use types::RespValue;

#[tokio::main]
async fn main() {
    let listener = TcpListener::bind("127.0.0.1:6379")
        .await
        .expect("Failed to bind to port 6379");

    println!("Redis clone running on {}", listener.local_addr().unwrap());

    // Shared command executor across all connections
    let executor = Arc::new(Mutex::new(CommandExecutor::new()));

    loop {
        match listener.accept().await {
            Ok((socket, addr)) => {
                println!("New client connected: {:?}", addr);
                let executor = Arc::clone(&executor);

                tokio::spawn(async move {
                    if let Err(e) = handle_connection(socket, executor).await {
                        eprintln!("Error handling connection from {:?}: {}", addr, e);
                    }
                    println!("Client disconnected: {:?}", addr);
                });
            }
            Err(e) => eprintln!("Failed to accept connection: {}", e),
        }
    }
}

/// Handle a single client connection
async fn handle_connection(
    mut socket: tokio::net::TcpStream,
    executor: Arc<Mutex<CommandExecutor>>,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut buffer = Vec::with_capacity(512);
    let mut temp_buf = [0u8; 512];

    loop {
        // Read data from the socket
        let bytes_read = socket.read(&mut temp_buf).await?;

        if bytes_read == 0 {
            // Connection closed
            break;
        }

        // Append to buffer
        buffer.extend_from_slice(&temp_buf[..bytes_read]);

        // Try to parse and process commands from the buffer
        while !buffer.is_empty() {
            match RespParser::parse(&buffer) {
                Ok((value, consumed)) => {
                    let response = process_command(value, &executor).await;

                    // Serialize and send response
                    let response_bytes = response.serialize();
                    socket.write_all(&response_bytes).await?;

                    // Remove consumed bytes from buffer
                    buffer.drain(..consumed);
                }
                Err(RespError::Incomplete { .. }) => {
                    // Not enough data yet, wait for more
                    break;
                }
                Err(e) => {
                    // Protocol error, send error response
                    eprintln!("Parse error: {}", e);
                    let error_response = RespValue::Error(format!("ERR {}", e));
                    socket.write_all(&error_response.serialize()).await?;

                    // Clear buffer to avoid infinite error loop
                    buffer.clear();
                    break;
                }
            }
        }

        // Prevent buffer from growing indefinitely
        if buffer.len() > 10 * 1024 * 1024 {
            // 10MB limit
            let error_response = RespValue::Error("ERR request too large".to_string());
            socket.write_all(&error_response.serialize()).await?;
            buffer.clear();
        }
    }

    Ok(())
}

/// Process a parsed RESP value as a command
async fn process_command(value: RespValue, executor: &Arc<Mutex<CommandExecutor>>) -> RespValue {
    match Command::from_resp(value) {
        Ok(command) => {
            let mut exec = executor.lock().await;
            exec.execute(command)
        }
        Err(e) => {
            eprintln!("Command error: {}", e);
            RespValue::Error(format!("ERR {}", e))
        }
    }
}
