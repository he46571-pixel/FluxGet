use serde_json::{json, Value};
use std::io::{self, BufRead, Write};
use std::time::Duration;

const MCP_PROTOCOL_VERSION: &str = "2024-11-05";

pub async fn run_stdio_mcp_server(port: u16) -> anyhow::Result<()> {
    let base_url = format!("http://127.0.0.1:{port}");
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(20))
        .build()?;

    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    std::thread::spawn(move || {
        let stdin = io::stdin();
        let reader = stdin.lock();
        for line in reader.lines() {
            match line {
                Ok(l) => {
                    if tx.send(l).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });

    while let Some(raw_line) = rx.recv().await {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                let err_resp = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": {
                        "code": -32700,
                        "message": format!("Parse error: {e}")
                    }
                });
                write_stdout_line(&err_resp)?;
                continue;
            }
        };

        if let Some(resp) = handle_jsonrpc_request(&client, &base_url, req).await {
            write_stdout_line(&resp)?;
        }
    }

    Ok(())
}

fn write_stdout_line(val: &Value) -> io::Result<()> {
    let line = serde_json::to_string(val)?;
    let mut stdout = io::stdout().lock();
    stdout.write_all(line.as_bytes())?;
    stdout.write_all(b"\n")?;
    stdout.flush()
}

pub async fn handle_jsonrpc_request(
    client: &reqwest::Client,
    base_url: &str,
    req: Value,
) -> Option<Value> {
    let id = req.get("id").cloned();
    let method = req.get("method").and_then(|v| v.as_str()).unwrap_or("");
    let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

    // JSON-RPC 2.0 notifications omit "id" and MUST NOT receive a response.
    let req_id = id?;

    let response = match method {
        "initialize" => {
            let client_ver = params
                .get("protocolVersion")
                .and_then(|v| v.as_str())
                .filter(|v| *v == "2024-11-05" || *v == "2025-03-26")
                .unwrap_or(MCP_PROTOCOL_VERSION);
            json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "protocolVersion": client_ver,
                    "capabilities": {
                        "tools": { "listChanged": false }
                    },
                    "serverInfo": {
                        "name": "fluxget-mcp",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }
            })
        }
        "ping" => json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {}
        }),
        "tools/list" => json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "tools": mcp_tool_definitions()
            }
        }),
        "tools/call" => {
            let tool_name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let tool_result = call_mcp_tool(client, base_url, tool_name, args).await;
            json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": tool_result
            })
        }
        _ => json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "error": {
                "code": -32601,
                "message": format!("Method not found: {method}")
            }
        }),
    };

    Some(response)
}

pub fn mcp_tool_definitions() -> Value {
    json!([
        {
            "name": "fluxget_list_tasks",
            "description": "List download tasks in FluxGet with status, progress, speed, and destination.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "status": {
                        "type": "string",
                        "description": "Optional status filter: queued, downloading, paused, completed, error"
                    }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "fluxget_add_download",
            "description": "Enqueue a new HTTP/HTTPS download task in FluxGet.",
            "inputSchema": {
                "type": "object",
                "required": ["url"],
                "properties": {
                    "url": { "type": "string", "description": "HTTP or HTTPS download URL" },
                    "filename": { "type": "string", "description": "Optional target filename" },
                    "saveDir": { "type": "string", "description": "Optional save directory path" },
                    "maxConnections": { "type": "integer", "minimum": 1, "maximum": 64 },
                    "proxyOverride": { "type": "string", "description": "Optional proxy URL or 'direct'" },
                    "expectedHash": { "type": "string", "description": "Optional sha256:<hex> or md5:<hex>" },
                    "startImmediately": { "type": "boolean", "default": true }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "fluxget_pause_task",
            "description": "Pause an active or queued download task by task ID.",
            "inputSchema": {
                "type": "object",
                "required": ["taskId"],
                "properties": {
                    "taskId": { "type": "string", "description": "Task UUID" }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "fluxget_resume_task",
            "description": "Resume a paused or interrupted download task by task ID.",
            "inputSchema": {
                "type": "object",
                "required": ["taskId"],
                "properties": {
                    "taskId": { "type": "string", "description": "Task UUID" }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "fluxget_cloud_search",
            "description": "Browse or search files across Google Drive, WebDAV, SMB, or Local spaces.",
            "inputSchema": {
                "type": "object",
                "required": ["targetKind"],
                "properties": {
                    "targetKind": { "type": "string", "enum": ["gdrive", "webdav", "local", "smb"] },
                    "profileId": { "type": "string", "description": "GDrive accountId or WebDAV profileId" },
                    "folderIdOrPath": { "type": "string", "default": "" },
                    "searchQuery": { "type": "string" },
                    "searchScope": { "type": "string", "enum": ["currentDir", "recursive", "global"] },
                    "matchMode": { "type": "string", "enum": ["contains", "exact", "wildcard", "regex"] },
                    "sortBy": { "type": "string", "enum": ["name", "modifiedTime", "size", "ext"] },
                    "sortDir": { "type": "string", "enum": ["asc", "desc"] },
                    "pageSize": { "type": "integer", "minimum": 1, "maximum": 200 }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "fluxget_model_hub_inspect",
            "description": "Inspect a GitHub Releases or HuggingFace model/dataset repository for files, quant tags, and SHA-256 hashes.",
            "inputSchema": {
                "type": "object",
                "required": ["urlOrRepo"],
                "properties": {
                    "urlOrRepo": { "type": "string", "description": "GitHub/HuggingFace URL or gh:owner/repo / hf:owner/repo" },
                    "proxyOverride": { "type": "string" }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "fluxget_cloud_watch_sync",
            "description": "Trigger immediate Cloud Watch Folder synchronization for a specific ruleId or all enabled rules.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "ruleId": { "type": "string", "description": "Optional CloudWatchRule ID; omit to sync all enabled rules" }
                },
                "additionalProperties": false
            }
        }
    ])
}

fn tool_ok(payload: Value) -> Value {
    let text = serde_json::to_string_pretty(&payload).unwrap_or_else(|_| payload.to_string());
    json!({
        "content": [{ "type": "text", "text": text }],
        "isError": false
    })
}

fn tool_err(msg: impl Into<String>) -> Value {
    json!({
        "content": [{ "type": "text", "text": msg.into() }],
        "isError": true
    })
}

async fn send_bridge_json(
    resp_res: Result<reqwest::Response, reqwest::Error>,
    base_url: &str,
) -> Result<Value, String> {
    let resp = resp_res.map_err(|e| {
        format!("無法連線至 FluxGet 本機服務 ({base_url})，請確認 FluxGet 主程式或 fluxget-daemon 正在執行: {e}")
    })?;
    let status = resp.status();
    let txt = resp.text().await.unwrap_or_default();
    let parsed = serde_json::from_str::<Value>(&txt).unwrap_or_else(|_| json!({ "raw": txt }));
    if !status.is_success() {
        let detail = parsed
            .get("error")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .unwrap_or_else(|| txt);
        return Err(format!("FluxGet API HTTP {}: {detail}", status.as_u16()));
    }
    Ok(parsed)
}

fn validate_task_id(raw: &str) -> Result<String, String> {
    let id = raw.trim();
    if id.is_empty()
        || id.len() > 128
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("taskId 格式無效".to_string());
    }
    Ok(id.to_string())
}

pub async fn call_mcp_tool(
    client: &reqwest::Client,
    base_url: &str,
    tool_name: &str,
    args: Value,
) -> Value {
    match tool_name {
        "fluxget_list_tasks" => {
            let status_filter = args
                .get("status")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty());
            let res = send_bridge_json(
                client.get(format!("{base_url}/api/v1/tasks")).send().await,
                base_url,
            )
            .await;
            match res {
                Ok(mut val) => {
                    if let (Some(filter), Some(arr)) = (status_filter, val.as_array_mut()) {
                        arr.retain(|item| {
                            item.get("status")
                                .and_then(|s| s.as_str())
                                .map(|s| s.eq_ignore_ascii_case(&filter))
                                .unwrap_or(false)
                        });
                    }
                    tool_ok(val)
                }
                Err(e) => tool_err(e),
            }
        }
        "fluxget_add_download" => {
            let url = args
                .get("url")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .unwrap_or("");
            if !url.starts_with("http://") && !url.starts_with("https://") {
                return tool_err("url 必須為 http:// 或 https:// 網址");
            }
            let mut body = serde_json::Map::new();
            body.insert("url".to_string(), json!(url));
            if let Some(f) = args.get("filename").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) {
                body.insert("filename".to_string(), json!(f.trim()));
            }
            if let Some(d) = args.get("saveDir").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) {
                body.insert("saveDir".to_string(), json!(d.trim()));
            }
            if let Some(mc) = args.get("maxConnections").and_then(|v| v.as_u64()) {
                body.insert("maxConnections".to_string(), json!(mc.clamp(1, 64)));
            }
            if let Some(px) = args.get("proxyOverride").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) {
                body.insert("proxyOverride".to_string(), json!(px.trim()));
            }
            if let Some(eh) = args.get("expectedHash").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) {
                body.insert("expectedHash".to_string(), json!(eh.trim()));
            }
            let start = args
                .get("startImmediately")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            body.insert("startImmediately".to_string(), json!(start));

            match send_bridge_json(
                client
                    .post(format!("{base_url}/api/v1/tasks"))
                    .json(&Value::Object(body))
                    .send()
                    .await,
                base_url,
            )
            .await
            {
                Ok(v) => tool_ok(v),
                Err(e) => tool_err(e),
            }
        }
        "fluxget_pause_task" => {
            let raw_id = args.get("taskId").and_then(|v| v.as_str()).unwrap_or("");
            let id = match validate_task_id(raw_id) {
                Ok(i) => i,
                Err(e) => return tool_err(e),
            };
            match send_bridge_json(
                client
                    .post(format!("{base_url}/api/v1/tasks/{id}/pause"))
                    .send()
                    .await,
                base_url,
            )
            .await
            {
                Ok(v) => tool_ok(v),
                Err(e) => tool_err(e),
            }
        }
        "fluxget_resume_task" => {
            let raw_id = args.get("taskId").and_then(|v| v.as_str()).unwrap_or("");
            let id = match validate_task_id(raw_id) {
                Ok(i) => i,
                Err(e) => return tool_err(e),
            };
            match send_bridge_json(
                client
                    .post(format!("{base_url}/api/v1/tasks/{id}/resume"))
                    .send()
                    .await,
                base_url,
            )
            .await
            {
                Ok(v) => tool_ok(v),
                Err(e) => tool_err(e),
            }
        }
        "fluxget_cloud_search" => {
            let target_kind = args
                .get("targetKind")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .unwrap_or("gdrive");
            let query = json!({
                "targetKind": target_kind,
                "profileId": args.get("profileId").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()),
                "folderIdOrPath": args.get("folderIdOrPath").and_then(|v| v.as_str()).unwrap_or(""),
                "sortBy": args.get("sortBy").and_then(|v| v.as_str()).unwrap_or("name"),
                "sortDir": args.get("sortDir").and_then(|v| v.as_str()).unwrap_or("asc"),
                "foldersFirst": true,
                "searchQuery": args.get("searchQuery").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()),
                "searchScope": args.get("searchScope").and_then(|v| v.as_str()).unwrap_or("currentDir"),
                "matchMode": args.get("matchMode").and_then(|v| v.as_str()).unwrap_or("contains"),
                "pageSize": args.get("pageSize").and_then(|v| v.as_u64()).unwrap_or(50).clamp(1, 200),
            });
            match send_bridge_json(
                client
                    .post(format!("{base_url}/api/v1/cloud/search"))
                    .json(&query)
                    .send()
                    .await,
                base_url,
            )
            .await
            {
                Ok(v) => tool_ok(v),
                Err(e) => tool_err(e),
            }
        }
        "fluxget_model_hub_inspect" => {
            let url_or_repo = args
                .get("urlOrRepo")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .unwrap_or("");
            if url_or_repo.is_empty() {
                return tool_err("urlOrRepo 不可為空");
            }
            let body = json!({
                "url": url_or_repo,
                "proxyOverride": args.get("proxyOverride").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()),
            });
            match send_bridge_json(
                client
                    .post(format!("{base_url}/api/v1/model-hub/inspect"))
                    .json(&body)
                    .send()
                    .await,
                base_url,
            )
            .await
            {
                Ok(v) => tool_ok(v),
                Err(e) => tool_err(e),
            }
        }
        "fluxget_cloud_watch_sync" => {
            let rule_id = args
                .get("ruleId")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let body = json!({ "ruleId": rule_id });
            match send_bridge_json(
                client
                    .post(format!("{base_url}/api/v1/cloud-watch/sync"))
                    .json(&body)
                    .send()
                    .await,
                base_url,
            )
            .await
            {
                Ok(v) => tool_ok(v),
                Err(e) => tool_err(e),
            }
        }
        other => tool_err(format!("Unknown tool: {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_mcp_initialize_and_tools_list() {
        let client = reqwest::Client::new();
        let init_resp = handle_jsonrpc_request(
            &client,
            "http://127.0.0.1:17890",
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": { "protocolVersion": "2024-11-05" }
            }),
        )
        .await
        .unwrap();
        assert_eq!(init_resp["result"]["serverInfo"]["name"], "fluxget-mcp");

        let list_resp = handle_jsonrpc_request(
            &client,
            "http://127.0.0.1:17890",
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/list"
            }),
        )
        .await
        .unwrap();
        let tools = list_resp["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 7);
    }

    #[tokio::test]
    async fn test_mcp_notification_and_validation() {
        let client = reqwest::Client::new();
        // Notification (no id) must return None
        let notif = handle_jsonrpc_request(
            &client,
            "http://127.0.0.1:17890",
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        )
        .await;
        assert!(notif.is_none());

        // Unsafe URL scheme rejected by fluxget_add_download
        let bad_url = call_mcp_tool(
            &client,
            "http://127.0.0.1:17890",
            "fluxget_add_download",
            json!({ "url": "file:///etc/passwd" }),
        )
        .await;
        assert_eq!(bad_url["isError"], true);
    }
}
