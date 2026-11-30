//! Chrome & Microsoft Edge Native Messaging Host (`com.fluxget.bridge`).
//! Implements Chrome's 4-byte little-endian length-prefixed stdio JSON framing:
//! 1. Reads intercepted download payload (URL, Cookie, Referer, User-Agent, Filename) from stdin.
//! 2. Checks if FluxGet (`127.0.0.1:17890`) is running; if not, automatically spawns `FluxGet.exe`!
//! 3. Forwards the download task to FluxGet and returns `{ "accepted": true }` to Chrome/Edge.

use serde_json::Value;
use std::io::{self, Read, Write};
use std::process::Command;
use std::time::Duration;

const BRIDGE_BASE: &str = "http://127.0.0.1:17890";

#[tokio::main(flavor = "current_thread")]
async fn main() {
    while let Some(msg) = read_native_message() {
        let reply = handle_extension_message(msg).await;
        if write_native_message(&reply).is_err() {
            break;
        }
    }
}

fn read_native_message() -> Option<Value> {
    let mut stdin = io::stdin().lock();
    let mut len_bytes = [0u8; 4];
    if stdin.read_exact(&mut len_bytes).is_err() {
        return None;
    }
    let len = u32::from_le_bytes(len_bytes) as usize;
    if len == 0 || len > 4 * 1024 * 1024 {
        return None;
    }
    let mut payload = vec![0u8; len];
    stdin.read_exact(&mut payload).ok()?;
    serde_json::from_slice(&payload).ok()
}

fn write_native_message(val: &Value) -> io::Result<()> {
    let bytes = serde_json::to_vec(val)?;
    let len = (bytes.len() as u32).to_le_bytes();
    let mut stdout = io::stdout().lock();
    stdout.write_all(&len)?;
    stdout.write_all(&bytes)?;
    stdout.flush()
}

async fn handle_extension_message(msg: Value) -> Value {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(4))
        .no_proxy()
        .build()
        .unwrap();

    let action = msg.get("action").and_then(|v| v.as_str()).unwrap_or("intercept");
    if action == "ping" {
        let alive = client
            .get(format!("{BRIDGE_BASE}/api/v1/health"))
            .send()
            .await
            .map(|r| r.status().is_success())
            .unwrap_or(false);
        return serde_json::json!({ "ok": true, "running": alive });
    }

    // Ensure desktop app is running; if closed, spawn FluxGet.exe in sibling directory on Windows
    if !is_bridge_alive(&client).await {
        try_spawn_desktop_app();
        for _ in 0..15 {
            tokio::time::sleep(Duration::from_millis(250)).await;
            if is_bridge_alive(&client).await {
                break;
            }
        }
    }

    let endpoint = if action == "media_intercept" {
        format!("{BRIDGE_BASE}/api/v1/media/intercept")
    } else if action == "model_hub_handoff" {
        format!("{BRIDGE_BASE}/api/v1/model-hub/handoff")
    } else {
        format!("{BRIDGE_BASE}/api/v1/intercept")
    };

    match client
        .post(endpoint)
        .json(&msg)
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => {
            resp.json::<Value>().await.unwrap_or_else(|_| serde_json::json!({ "accepted": true }))
        }
        Ok(resp) => serde_json::json!({
            "accepted": false,
            "error": format!("FluxGet bridge returned HTTP {}", resp.status().as_u16())
        }),
        Err(e) => serde_json::json!({
            "accepted": false,
            "error": format!("無法連線至 FluxGet 主程式: {e}")
        }),
    }
}

async fn is_bridge_alive(client: &reqwest::Client) -> bool {
    client
        .get(format!("{BRIDGE_BASE}/api/v1/health"))
        .send()
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false)
}

fn try_spawn_desktop_app() {
    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(dir) = exe_path.parent() {
            let candidates: &[&str] = if cfg!(target_os = "windows") {
                &["FluxGet.exe", "fluxget-desktop.exe"]
            } else {
                &["fluxget-desktop", "FluxGet"]
            };
            for name in candidates {
                let candidate = dir.join(name);
                if candidate.exists() {
                    let _ = Command::new(candidate).spawn();
                    break;
                }
            }
        }
    }
}
