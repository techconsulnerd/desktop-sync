use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::Duration;

use tokio::process::Command;

use crate::error::AppError;
use crate::rclone::sidecar::RcloneSidecar;

pub fn command(mode: &str) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--exact",
            "rclone::test_support::process_fixture",
            "--ignored",
            "--nocapture",
        ])
        .env("RCLONE_TEST_MODE", mode);
    command
}

pub fn sidecar(mode: &str) -> Result<RcloneSidecar, AppError> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let mut command = command(mode);
    command.env("RCLONE_TEST_PORT", port.to_string());
    RcloneSidecar::spawn_command(
        command,
        port,
        "test-user".to_string(),
        "test-pass".to_string(),
    )
}

#[test]
#[ignore = "child-process fixture invoked only by process lifecycle tests"]
fn process_fixture() {
    let Ok(mode) = std::env::var("RCLONE_TEST_MODE") else {
        return;
    };
    if mode.starts_with("sidecar") {
        let port: u16 = std::env::var("RCLONE_TEST_PORT").unwrap().parse().unwrap();
        let listener = TcpListener::bind(("127.0.0.1", port)).unwrap();
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut request = Vec::new();
            let mut buffer = [0; 1024];
            let header_end = loop {
                let count = stream.read(&mut buffer).unwrap();
                if count == 0 {
                    break None;
                }
                request.extend_from_slice(&buffer[..count]);
                if let Some(end) = request.windows(4).position(|bytes| bytes == b"\r\n\r\n") {
                    break Some(end + 4);
                }
            };
            let Some(header_end) = header_end else {
                continue;
            };
            let headers = String::from_utf8_lossy(&request[..header_end]).to_string();
            let content_length = headers
                .lines()
                .filter_map(|line| line.split_once(':'))
                .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                .map(|(_, value)| value.trim().parse::<usize>().unwrap())
                .unwrap_or(0);
            while request.len() < header_end + content_length {
                let count = stream.read(&mut buffer).unwrap();
                if count == 0 {
                    break;
                }
                request.extend_from_slice(&buffer[..count]);
            }
            let body = r#"{"version":"v-test","os":"test","arch":"test","osVersion":"test"}"#;
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(response.as_bytes());
            if headers.starts_with("POST /core/stats ") {
                std::process::exit(0);
            }
        }
        return;
    }
    if mode == "hang" {
        std::thread::sleep(Duration::from_secs(60));
        return;
    }
    if mode == "oversize" {
        let _ = std::io::stdout().write_all(&vec![b'x'; 1024 * 1024 + 8192]);
        return;
    }
    if mode == "stderr-pressure" {
        std::io::stderr()
            .write_all(&vec![b'x'; 256 * 1024])
            .unwrap();
    }
    if mode == "auth-env" {
        let payload = serde_json::json!({
            "access_token": "dummy-process-token",
            "drive_client_id": std::env::var("RCLONE_DRIVE_CLIENT_ID").ok(),
            "drive_client_secret": std::env::var("RCLONE_DRIVE_CLIENT_SECRET").ok(),
            "dropbox_client_id": std::env::var("RCLONE_DROPBOX_CLIENT_ID").ok(),
            "dropbox_client_secret": std::env::var("RCLONE_DROPBOX_CLIENT_SECRET").ok(),
        });
        println!("Paste the following into your remote machine --->");
        println!("{payload}");
        println!("<---End paste");
        std::io::stdout().flush().unwrap();
        return;
    }
    if mode == "url" {
        let mut stderr = std::io::stderr();
        writeln!(
            stderr,
            "2026/11/23 10:00:00 NOTICE: Please go to the following link: \
             http://127.0.0.1:53682/auth?state=test-state",
        )
        .unwrap();
        stderr.flush().unwrap();
    }
    println!("Paste the following into your remote machine --->");
    println!("{{\"access_token\":\"dummy-process-token\"}}");
    println!("<---End paste");
    std::io::stdout().flush().unwrap();
    if mode == "failure" {
        std::process::exit(7);
    }
    if mode == "hang-after-output" {
        std::thread::sleep(Duration::from_secs(60));
    }
}
