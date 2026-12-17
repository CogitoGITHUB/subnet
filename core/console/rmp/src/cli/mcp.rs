//! A read-only Model Context Protocol server over standard input and output.
//!
//! It reuses the same read-only commands as the CLI: no tool changes
//! playback, the queue or the library, and none starts the playback server.

use super::*;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

/// Newest MCP revision this server speaks.
const MCP_PROTOCOL_VERSION: &str = "2025-06-18";

pub async fn run(client: Client) -> Result<()> {
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let mut stdout = tokio::io::stdout();
    while let Some(line) = lines.next_line().await? {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let message: Value = match serde_json::from_str(line) {
            Ok(message) => message,
            Err(error) => {
                write(
                    &mut stdout,
                    failure(Value::Null, -32700, format!("Parse error: {error}")),
                )
                .await?;
                continue;
            }
        };
        let id = message.get("id").cloned();
        let Some(method) = message.get("method").and_then(Value::as_str) else {
            if let Some(id) = id {
                write(
                    &mut stdout,
                    failure(id, -32600, "Invalid request: missing method"),
                )
                .await?;
            }
            continue;
        };
        match method {
            "initialize" => {
                let requested = message
                    .pointer("/params/protocolVersion")
                    .and_then(Value::as_str);
                let protocol = match requested {
                    Some("2024-11-05") => "2024-11-05",
                    Some("2025-03-26") => "2025-03-26",
                    _ => MCP_PROTOCOL_VERSION,
                };
                if let Some(id) = id {
                    write(
                        &mut stdout,
                        success(
                            id,
                            json!({
                                "protocolVersion": protocol,
                                "capabilities": {"tools": {}},
                                "serverInfo": {"name": "rmp", "version": env!("CARGO_PKG_VERSION")},
                                "instructions": "Read-only music player tools. They never change playback, the queue or the library, and never start the server."
                            }),
                        ),
                    )
                    .await?;
                }
            }
            "notifications/initialized" => {}
            "ping" => {
                if let Some(id) = id {
                    write(&mut stdout, success(id, json!({}))).await?;
                }
            }
            "tools/list" => {
                if let Some(id) = id {
                    write(&mut stdout, success(id, json!({"tools": tools()}))).await?;
                }
            }
            "tools/call" => {
                let Some(id) = id else { continue };
                let params = message.get("params").cloned().unwrap_or(Value::Null);
                let Some(name) = params.get("name").and_then(Value::as_str) else {
                    write(
                        &mut stdout,
                        failure(id, -32602, "tools/call needs a tool name"),
                    )
                    .await?;
                    continue;
                };
                if !known(name) {
                    write(
                        &mut stdout,
                        failure(id, -32602, format!("Unknown tool: {name}")),
                    )
                    .await?;
                    continue;
                }
                let arguments = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                if !arguments.is_object() {
                    write(
                        &mut stdout,
                        failure(id, -32602, "Tool arguments must be an object"),
                    )
                    .await?;
                    continue;
                }
                let (text, is_error) = call_tool(&client, name, &arguments).await;
                write(
                    &mut stdout,
                    success(
                        id,
                        json!({
                            "content": [{"type": "text", "text": text}],
                            "isError": is_error
                        }),
                    ),
                )
                .await?;
            }
            // The client is finished; acknowledge and stop serving.
            "shutdown" => {
                if let Some(id) = id {
                    write(&mut stdout, success(id, Value::Null)).await?;
                }
                break;
            }
            "exit" => break,
            other => {
                if let Some(id) = id {
                    write(
                        &mut stdout,
                        failure(id, -32601, format!("Method not found: {other}")),
                    )
                    .await?;
                }
            }
        }
    }
    Ok(())
}

async fn write(stdout: &mut tokio::io::Stdout, message: Value) -> Result<()> {
    let mut bytes = serde_json::to_vec(&message)?;
    bytes.push(b'\n');
    stdout.write_all(&bytes).await?;
    stdout.flush().await?;
    Ok(())
}

fn success(id: Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn failure(id: Value, code: i64, message: impl Into<String>) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message.into()}})
}

fn known(name: &str) -> bool {
    matches!(
        name,
        "rmp_status"
            | "rmp_now_playing"
            | "rmp_queue"
            | "rmp_library_search"
            | "rmp_library_list"
            | "rmp_library_track"
            | "rmp_sleep_status"
            | "rmp_cast_status"
            | "rmp_doctor"
    )
}

fn tools() -> Value {
    json!([
        tool(
            "rmp_status",
            "Read the full playback state: status, volume, position, shuffle, repeat and the whole queue.",
            empty_schema()
        ),
        tool(
            "rmp_now_playing",
            "Read the current track, position, remaining time and playback settings without the full queue.",
            empty_schema()
        ),
        tool(
            "rmp_queue",
            "Read the shared queue, optionally paged. Entries are queue entries with their own IDs.",
            page_schema()
        ),
        tool(
            "rmp_library_search",
            "Search the library catalog by text or by title, artist and album fields.",
            json!({
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "Substring of the combined title, artist and album text."},
                    "title": {"type": "string", "description": "Title filter, combined with the other fields."},
                    "artist": {"type": "string", "description": "Artist filter, combined with the other fields."},
                    "album": {"type": "string", "description": "Album filter, combined with the other fields."},
                    "exclude": {"type": "array", "items": {"type": "string"}, "description": "Remove matches from the combined text."},
                    "exact": {"type": "boolean", "description": "Match field filters exactly; needs title, artist or album."},
                    "kind": {"type": "string", "enum": ["audio", "video", "radio"], "description": "Keep one catalog kind."},
                    "offset": {"type": "integer", "minimum": 0, "default": 0},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 1000, "default": 200}
                },
                "additionalProperties": false
            })
        ),
        tool(
            "rmp_library_list",
            "List indexed library tracks, optionally paged or restricted to one catalog kind.",
            json!({
                "type": "object",
                "properties": {
                    "kind": {"type": "string", "enum": ["audio", "video", "radio"], "description": "Keep one catalog kind."},
                    "offset": {"type": "integer", "minimum": 0, "default": 0},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 1000, "default": 200}
                },
                "additionalProperties": false
            })
        ),
        tool(
            "rmp_library_track",
            "Read one library track by its library ID.",
            json!({
                "type": "object",
                "properties": {"id": {"type": "string", "description": "Library track ID."}},
                "required": ["id"],
                "additionalProperties": false
            })
        ),
        tool(
            "rmp_sleep_status",
            "Read the scheduled stop reservation, if any.",
            empty_schema()
        ),
        tool(
            "rmp_cast_status",
            "Describe the server's Ogg Opus audio cast without subscribing to it.",
            empty_schema()
        ),
        tool(
            "rmp_doctor",
            "Inspect runtime paths, server health, terminal environment and the default audio device.",
            empty_schema()
        ),
    ])
}

fn tool(name: &str, description: &str, input_schema: Value) -> Value {
    json!({"name": name, "description": description, "inputSchema": input_schema})
}

fn empty_schema() -> Value {
    json!({"type": "object", "properties": {}, "additionalProperties": false})
}

fn page_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "offset": {"type": "integer", "minimum": 0, "default": 0},
            "limit": {"type": "integer", "minimum": 1, "maximum": 1000, "default": 200}
        },
        "additionalProperties": false
    })
}

async fn call_tool(client: &Client, name: &str, arguments: &Value) -> (String, bool) {
    match execute(client, name, arguments).await {
        Ok(data) => (
            serde_json::to_string_pretty(&data).unwrap_or_else(|_| data.to_string()),
            false,
        ),
        Err(error) => (format!("{error:#}"), true),
    }
}

async fn execute(client: &Client, name: &str, arguments: &Value) -> Result<Value> {
    match name {
        "rmp_status" => request(client, Command::Status).await,
        "rmp_now_playing" => request(client, Command::Now).await,
        "rmp_queue" => {
            let (offset, limit) = page(arguments)?;
            request(client, Command::QueuePage { offset, limit }).await
        }
        "rmp_library_search" => {
            let title = text(arguments, "title")?;
            let artist = text(arguments, "artist")?;
            let album = text(arguments, "album")?;
            let exact = flag(arguments, "exact")?;
            if exact && title.is_none() && artist.is_none() && album.is_none() {
                bail!("exact needs title, artist or album");
            }
            let (offset, limit) = page(arguments)?;
            request(
                client,
                Command::LibrarySearch {
                    filter: SearchFilter {
                        query: text(arguments, "query")?.unwrap_or_default(),
                        title,
                        artist,
                        album,
                        exclude: strings(arguments, "exclude")?,
                        exact,
                        kind: kind(arguments)?,
                    },
                    offset,
                    limit,
                },
            )
            .await
        }
        "rmp_library_list" => {
            let (offset, limit) = page(arguments)?;
            request(
                client,
                Command::LibraryList {
                    query: String::new(),
                    offset,
                    limit,
                    anchor: None,
                    kind: kind(arguments)?,
                },
            )
            .await
        }
        "rmp_library_track" => {
            let id = text(arguments, "id")?
                .ok_or_else(|| ApiError::new("invalid_arguments", "id is required"))?;
            request(client, Command::LibraryTrack { id }).await
        }
        "rmp_sleep_status" => request(client, Command::SleepStatus).await,
        "rmp_cast_status" => request(client, Command::CastInfo).await,
        "rmp_doctor" => doctor_data(client, &client.paths).await,
        _ => unreachable!("tool name was checked"),
    }
}

async fn request(client: &Client, command: Command) -> Result<Value> {
    client
        .request(command)
        .await?
        .into_data()
        .map_err(Into::into)
}

fn text(arguments: &Value, key: &str) -> Result<Option<String>> {
    match arguments.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => bail!("{key} must be a string"),
    }
}

fn number(arguments: &Value, key: &str) -> Result<Option<u64>> {
    match arguments.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value.as_u64().map(Some).ok_or_else(|| {
            ApiError::new(
                "invalid_arguments",
                format!("{key} must be a non-negative integer"),
            )
            .into()
        }),
    }
}

fn flag(arguments: &Value, key: &str) -> Result<bool> {
    match arguments.get(key) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(value)) => Ok(*value),
        Some(_) => bail!("{key} must be a boolean"),
    }
}

fn strings(arguments: &Value, key: &str) -> Result<Vec<String>> {
    match arguments.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(values)) => values
            .iter()
            .map(|value| {
                value.as_str().map(ToOwned::to_owned).ok_or_else(|| {
                    ApiError::new("invalid_arguments", format!("{key} must hold strings")).into()
                })
            })
            .collect(),
        Some(_) => bail!("{key} must be an array of strings"),
    }
}

fn kind(arguments: &Value) -> Result<Option<Kind>> {
    match text(arguments, "kind")?.as_deref() {
        None => Ok(None),
        Some("audio") => Ok(Some(Kind::Audio)),
        Some("video") => Ok(Some(Kind::Video)),
        Some("radio") => Ok(Some(Kind::Radio)),
        Some(other) => bail!("kind must be audio, video or radio, not {other}"),
    }
}

fn page(arguments: &Value) -> Result<(usize, usize)> {
    let offset = number(arguments, "offset")?.unwrap_or(0);
    let limit = number(arguments, "limit")?.unwrap_or(200);
    if !(1..=1000).contains(&limit) {
        bail!("limit must be between 1 and 1000");
    }
    Ok((offset as usize, limit as usize))
}
