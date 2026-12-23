#[path = "../client.rs"]
mod client;

use std::sync::Arc;

use anyhow::{Context, Result};
use client::FrameflowClient;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

const PROTOCOL_VERSION: &str = "2024-11-05";

#[tokio::main]
async fn main() -> Result<()> {
    dotenvy::dotenv().ok();
    let server_url =
        std::env::var("FRAMEFLOW_URL").unwrap_or_else(|_| "http://127.0.0.1:8787".to_owned());
    let client = Arc::new(FrameflowClient::new(server_url)?);
    let stdin = tokio::io::stdin();
    let mut lines = BufReader::new(stdin).lines();
    let mut stdout = tokio::io::stdout();

    while let Some(line) = lines.next_line().await? {
        if line.trim().is_empty() {
            continue;
        }
        let request = match serde_json::from_str::<Value>(&line) {
            Ok(value) => value,
            Err(error) => {
                write_message(
                    &mut stdout,
                    &jsonrpc_error(Value::Null, -32700, format!("parse error: {error}")),
                )
                .await?;
                continue;
            }
        };
        if request.get("id").is_none() {
            handle_notification(&request);
            continue;
        }
        let id = request.get("id").cloned().unwrap_or(Value::Null);
        let response = handle_request(client.clone(), &request, id.clone()).await;
        write_message(&mut stdout, &response).await?;
    }
    Ok(())
}

fn handle_notification(request: &Value) {
    let _ = request.get("method").and_then(Value::as_str);
}

async fn handle_request(client: Arc<FrameflowClient>, request: &Value, id: Value) -> Value {
    let method = request
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or_default();
    match method {
        "initialize" => jsonrpc_result(
            id,
            json!({
                "protocolVersion": request
                    .pointer("/params/protocolVersion")
                    .and_then(Value::as_str)
                    .unwrap_or(PROTOCOL_VERSION),
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "frameflow", "version": env!("CARGO_PKG_VERSION") },
                "instructions": "Use Frameflow tools to manage local video tasks. Analyze and render run in the background, so poll get_task until the stage changes."
            }),
        ),
        "ping" => jsonrpc_result(id, json!({})),
        "tools/list" => jsonrpc_result(id, json!({ "tools": tool_definitions() })),
        "tools/call" => {
            let name = request.pointer("/params/name").and_then(Value::as_str);
            let arguments = request
                .pointer("/params/arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            match name {
                Some(name) => match call_tool(&client, name, arguments).await {
                    Ok(value) => jsonrpc_result(id, tool_success(value)),
                    Err(error) => jsonrpc_result(id, tool_failure(error.to_string())),
                },
                None => jsonrpc_error(id, -32602, "tools/call requires params.name"),
            }
        }
        _ => jsonrpc_error(id, -32601, format!("method not found: {method}")),
    }
}

async fn call_tool(client: &FrameflowClient, name: &str, args: Value) -> Result<Value> {
    match name {
        "health" => client.get("/api/health").await,
        "list_tasks" => client.get("/api/tasks").await,
        "get_task" => {
            let id = required_string(&args, "id")?;
            client.get(&format!("/api/tasks/{id}")).await
        }
        "import_video" => {
            require_rights(&args)?;
            let file = required_string(&args, "file")?;
            let title = optional_string(&args, "title");
            let description = optional_string(&args, "description").unwrap_or_default();
            let tags = string_array(&args, "tags")?;
            client
                .import_video(std::path::Path::new(file), title, description, &tags)
                .await
        }
        "resolve_douyin" => {
            require_rights(&args)?;
            let link = required_string(&args, "link")?;
            client
                .post(
                    "/api/resolve",
                    json!({ "link": link, "rights_confirmed": true }),
                )
                .await
        }
        "analyze_video" => {
            let id = required_string(&args, "id")?;
            client
                .post(
                    &format!("/api/tasks/{id}/analyze"),
                    json!({ "scene_threshold": args.get("scene_threshold"), "min_shot_seconds": args.get("min_shot_seconds") }),
                )
                .await
        }
        "set_covers" => {
            let id = required_string(&args, "id")?;
            client
                .set_covers(
                    id,
                    optional_string(&args, "portrait").map(std::path::Path::new),
                    optional_string(&args, "landscape").map(std::path::Path::new),
                )
                .await
        }
        "render_video" => {
            let id = required_string(&args, "id")?;
            let aspect = required_string(&args, "aspect")?;
            client
                .post(
                    &format!("/api/tasks/{id}/render"),
                    json!({ "aspect": aspect }),
                )
                .await
        }
        "prepare_publish_package" => {
            require_rights(&args)?;
            let id = required_string(&args, "id")?;
            let platforms = string_array(&args, "platforms")?;
            let creative_statement = optional_string(&args, "creative_statement").unwrap_or("none");
            client
                .post(
                    &format!("/api/tasks/{id}/publish"),
                    json!({
                        "platforms": platforms,
                        "rights_confirmed": true,
                        "creative_statement": creative_statement,
                    }),
                )
                .await
        }
        _ => anyhow::bail!("unknown Frameflow tool: {name}"),
    }
}

fn tool_definitions() -> Value {
    json!([
        tool(
            "health",
            "Check whether the local Frameflow server is reachable.",
            object_schema(json!({}))
        ),
        tool(
            "list_tasks",
            "List all saved video tasks.",
            object_schema(json!({}))
        ),
        tool(
            "get_task",
            "Read one video task, including its current stage and analysis result.",
            object_schema_with_required(
                json!({
                    "id": { "type": "string", "description": "Task UUID" }
                }),
                &["id"]
            )
        ),
        tool(
            "import_video",
            "Import a local video file into Frameflow.",
            object_schema_with_required(
                json!({
                    "file": { "type": "string", "description": "Absolute or relative path to an MP4, MOV, M4V, MKV, WebM, or AVI file" },
                    "title": { "type": "string" },
                    "description": { "type": "string" },
                    "tags": { "type": "array", "items": { "type": "string" } },
                    "rights_confirmed": { "type": "boolean", "description": "Confirm that you own this content or have permission to process it" }
                }),
                &["file", "rights_confirmed"]
            )
        ),
        tool(
            "resolve_douyin",
            "Resolve and import a public Douyin link.",
            object_schema_with_required(
                json!({
                    "link": { "type": "string" },
                    "rights_confirmed": { "type": "boolean", "description": "Confirm that you own this content or have permission to process it" }
                }),
                &["link", "rights_confirmed"]
            )
        ),
        tool(
            "analyze_video",
            "Start local FFprobe, FFmpeg, and shot-boundary analysis for an imported task.",
            object_schema_with_required(
                json!({
                    "id": { "type": "string" },
                    "scene_threshold": { "type": "number", "minimum": 0.05, "maximum": 0.95 },
                    "min_shot_seconds": { "type":"number","minimum":0.25,"maximum":10 }
                }),
                &["id"]
            )
        ),
        tool(
            "set_covers",
            "Attach one or both JPG/PNG covers to a local task. Supply at least one path. This invalidates the active package.",
            object_schema_with_required(
                json!({
                    "id":{"type":"string"},
                    "portrait":{"type":"string","description":"Local 3:4 image file"},
                    "landscape":{"type":"string","description":"Local 4:3 image file"}
                }),
                &["id"]
            )
        ),
        tool(
            "render_video",
            "Start an FFmpeg render in vertical, square, or landscape format.",
            object_schema_with_required(
                json!({
                    "id": { "type": "string" },
                    "aspect": { "type": "string", "enum": ["vertical", "square", "landscape"] }
                }),
                &["id", "aspect"]
            )
        ),
        tool(
            "prepare_publish_package",
            "Create a local video and manifest package for manual publishing.",
            object_schema_with_required(
                json!({
                    "id": { "type": "string" },
                    "platforms": { "type": "array", "items": { "type": "string", "enum": ["douyin", "wechat_channels", "bilibili", "baijiahao", "toutiao", "kuaishou", "xiaohongshu", "tomato_video"] }, "minItems": 1 },
                    "creative_statement": { "type": "string", "enum": ["none", "ai_generated", "fiction", "marketing", "personal_opinion", "repost", "self_made_no_repost"] },
                    "rights_confirmed": { "type": "boolean", "description": "Confirm that you have rights to publish this video on the selected platforms" }
                }),
                &["id", "platforms", "rights_confirmed"]
            )
        )
    ])
}

fn tool(name: &str, description: &str, input_schema: Value) -> Value {
    json!({ "name": name, "description": description, "inputSchema": input_schema })
}

fn object_schema(properties: Value) -> Value {
    object_schema_with_required(properties, &[])
}

fn object_schema_with_required(properties: Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": properties, "required": required, "additionalProperties": false })
}

fn required_string<'a>(args: &'a Value, name: &str) -> Result<&'a str> {
    args.get(name)
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .with_context(|| format!("argument '{name}' must be a non-empty string"))
}

fn optional_string<'a>(args: &'a Value, name: &str) -> Option<&'a str> {
    args.get(name)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
}

fn string_array(args: &Value, name: &str) -> Result<Vec<String>> {
    match args.get(name) {
        None => Ok(Vec::new()),
        Some(Value::Array(values)) => values
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .map(ToOwned::to_owned)
                    .with_context(|| format!("all values in '{name}' must be strings"))
            })
            .collect(),
        Some(_) => anyhow::bail!("argument '{name}' must be an array of strings"),
    }
}

fn require_rights(args: &Value) -> Result<()> {
    if args.get("rights_confirmed").and_then(Value::as_bool) != Some(true) {
        anyhow::bail!("rights_confirmed must be true");
    }
    Ok(())
}

fn jsonrpc_result(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn jsonrpc_error(id: Value, code: i64, message: impl Into<String>) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message.into() } })
}

fn tool_success(value: Value) -> Value {
    json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&value).unwrap_or_else(|_| value.to_string()) }], "structuredContent": value, "isError": false })
}

fn tool_failure(message: String) -> Value {
    json!({ "content": [{ "type": "text", "text": message }], "isError": true })
}

async fn write_message(stdout: &mut tokio::io::Stdout, message: &Value) -> Result<()> {
    let mut bytes = serde_json::to_vec(message)?;
    bytes.push(b'\n');
    stdout
        .write_all(&bytes)
        .await
        .context("write MCP response")?;
    stdout.flush().await.context("flush MCP response")?;
    Ok(())
}
