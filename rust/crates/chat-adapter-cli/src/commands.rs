//! 子命令实现。
//!
//! 每个命令做三件事：拼请求、解析响应、决定输出什么字段。业务规则全在
//! 服务端，这里不重复判断。

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};

use crate::cli::{
    Cli, Command, ConvCommand, FileCommand, FriendCommand, MsgCommand, PrefCommand, StateCommand,
};
use crate::client::{ApiClient, CliError};
use crate::output::{emit_json, EXIT_OK, EXIT_USAGE};

/// 命令的最终结果：要么成功（已输出），要么失败（带退出码）。
pub type CommandResult = Result<(), (i32, Map<String, Value>)>;

/// 跑一条命令。
pub async fn run(cli: Cli) -> CommandResult {
    let client = ApiClient::new(&cli.server, cli.token.clone());
    let as_json = cli.json;

    let result: Result<Value, CliError> = match cli.command {
        Command::Version => {
            // 版本不需要网络，直接输出
            if as_json {
                emit_json(true, json!({"version": env!("CARGO_PKG_VERSION")}), as_json);
            } else {
                println!("{}", env!("CARGO_PKG_VERSION"));
            }
            return Ok(());
        }
        Command::Health => {
            client
                .call(reqwest::Method::GET, "/health", None, None)
                .await
        }
        Command::Register {
            handle,
            password,
            display_name,
        } => {
            let body = json!({
                "handle": handle,
                "password": password,
                "display_name": display_name.unwrap_or_default(),
            });
            client
                .call(
                    reqwest::Method::POST,
                    "/api/auth/register",
                    None,
                    Some(&body),
                )
                .await
        }
        Command::Login { handle, password } => {
            let body = json!({"handle": handle, "password": password});
            client
                .call(reqwest::Method::POST, "/api/auth/login", None, Some(&body))
                .await
        }
        Command::Logout => {
            client
                .call(
                    reqwest::Method::POST,
                    "/api/auth/logout",
                    None,
                    Some(&json!({})),
                )
                .await
        }
        Command::Whoami => {
            client
                .call(reqwest::Method::GET, "/api/me", None, None)
                .await
        }
        Command::Me {
            display_name,
            avatar,
            clear_avatar,
        } => run_me(&client, display_name, avatar, clear_avatar).await,
        Command::Bridge { conv, no_images } => {
            // bridge 是长循环，跑完就是进程结束。它自己往 stdout 打 JSON，
            // 不走 emit。
            let token = cli.token.clone().unwrap_or_default();
            if token.is_empty() {
                return Err((
                    EXIT_USAGE,
                    error_payload("auth.token_missing", "bridge 需要 --token"),
                ));
            }
            crate::bridge::run(&cli.server, &token, conv, !no_images).await;
            return Ok(());
        }
        Command::Conv(cmd) => run_conv(&client, cmd).await,
        Command::Msg(cmd) => run_msg(&client, cmd).await,
        Command::State(cmd) => run_state(&client, cmd).await,
        Command::Friend(cmd) => run_friend(&client, cmd).await,
        Command::File(cmd) => run_file(&client, cmd).await,
        Command::Pref(cmd) => run_pref(&client, cmd).await,
        Command::Read { conv, seq } => {
            client
                .call(
                    reqwest::Method::POST,
                    &format!("/api/conversations/{conv}/read"),
                    None,
                    Some(&json!({"seq": seq})),
                )
                .await
        }
    };

    match result {
        Ok(value) => {
            emit_json(true, value, as_json);
            Ok(())
        }
        Err(error) => Err((error.exit_code, error.payload)),
    }
}

// ---------------------------------------------------------------------------
// 会话
// ---------------------------------------------------------------------------

async fn run_conv(client: &ApiClient, cmd: ConvCommand) -> Result<Value, CliError> {
    match cmd {
        ConvCommand::Ls => {
            client
                .call(reqwest::Method::GET, "/api/conversations", None, None)
                .await
        }
        ConvCommand::Show { id } => {
            client
                .call(
                    reqwest::Method::GET,
                    &format!("/api/conversations/{id}"),
                    None,
                    None,
                )
                .await
        }
        ConvCommand::Leave { conv } => {
            client
                .call(
                    reqwest::Method::POST,
                    &format!("/api/conversations/{conv}/leave"),
                    None,
                    Some(&json!({})),
                )
                .await
        }
        ConvCommand::Dissolve { conv } => {
            client
                .call(
                    reqwest::Method::POST,
                    &format!("/api/conversations/{conv}/dissolve"),
                    None,
                    Some(&json!({})),
                )
                .await
        }
        ConvCommand::Rename { conv, title } => {
            // PATCH 而不是 PUT：只改 title 一个字段，其他字段不动。
            // 用 PUT 会让人以为要传完整的 conversation。
            client
                .call(
                    reqwest::Method::PATCH,
                    &format!("/api/conversations/{conv}"),
                    None,
                    Some(&json!({ "title": title })),
                )
                .await
        }
        ConvCommand::New {
            kind,
            title,
            members,
        } => {
            // 成员可以是 @handle 或 ID，统一解析成 ID
            let mut member_ids = Vec::new();
            for member in &members {
                member_ids.push(resolve_user_id(client, member).await?);
            }

            let body = json!({
                "kind": kind,
                "title": title,
                "member_ids": member_ids,
            });
            client
                .call(
                    reqwest::Method::POST,
                    "/api/conversations",
                    None,
                    Some(&body),
                )
                .await
        }
        ConvCommand::Invite { conv, user } => {
            let user_id = resolve_user_id(client, &user).await?;
            client
                .call(
                    reqwest::Method::POST,
                    &format!("/api/conversations/{conv}/members"),
                    None,
                    Some(&json!({"user_id": user_id})),
                )
                .await
        }
    }
}

// ---------------------------------------------------------------------------
// 消息
// ---------------------------------------------------------------------------

async fn run_msg(client: &ApiClient, cmd: MsgCommand) -> Result<Value, CliError> {
    match cmd {
        MsgCommand::Log {
            conv,
            after_seq,
            limit,
        } => {
            client
                .call(
                    reqwest::Method::GET,
                    &format!(
                        "/api/conversations/{conv}/messages?after_seq={after_seq}&limit={limit}"
                    ),
                    None,
                    None,
                )
                .await
        }
        MsgCommand::Get { id } => {
            client
                .call(
                    reqwest::Method::GET,
                    &format!("/api/messages/{id}"),
                    None,
                    None,
                )
                .await
        }
        MsgCommand::Prepare { file } => {
            let rich = read_rich_file(&file)?;
            client
                .call(
                    reqwest::Method::POST,
                    "/api/messages/rich/prepare",
                    None,
                    Some(&rich),
                )
                .await
        }
        MsgCommand::Send {
            conv,
            text,
            segments,
            delay,
            rich_file,
            image,
        } => {
            let body = build_send_body(text, segments, delay, rich_file.as_deref(), image)?;
            client
                .call(
                    reqwest::Method::POST,
                    &format!("/api/conversations/{conv}/messages"),
                    None,
                    Some(&body),
                )
                .await
        }
    }
}

/// 组装发消息的请求体。
///
/// 互斥关系：`--rich-file`、`--image`、`--text`/`--segment` 三者只能选一种。
/// 同时给了多个时按优先级取，但**明确报错更好**——静默取一个会让用户以为
/// 另一个也生效了。
fn build_send_body(
    text: Option<String>,
    segments: Vec<String>,
    delay: i64,
    rich_file: Option<&str>,
    image: Option<String>,
) -> Result<Value, CliError> {
    let has_text = text.is_some() || !segments.is_empty();
    let given = [rich_file.is_some(), image.is_some(), has_text]
        .iter()
        .filter(|x| **x)
        .count();

    if given == 0 {
        return Err(usage_error(
            "msg.invalid",
            "要给 --text、--segment、--rich-file 或 --image 之一",
        ));
    }
    if given > 1 {
        return Err(usage_error(
            "msg.invalid",
            "--rich-file、--image、--text/--segment 不能同时给",
        ));
    }

    if let Some(path) = rich_file {
        let rich = read_rich_file(path)?;
        return Ok(json!({"kind": "rich", "rich": rich}));
    }

    if let Some(file_id) = image {
        return Ok(json!({"kind": "image", "file_id": file_id}));
    }

    if !segments.is_empty() {
        let items: Vec<Value> = segments
            .iter()
            .map(|s| json!({"text": s, "delay_ms": delay}))
            .collect();
        return Ok(json!({"kind": "text", "segments": items}));
    }

    Ok(json!({"kind": "text", "text": text.unwrap_or_default()}))
}

/// 读富消息 JSON 文件。
///
/// **要去掉 BOM**。Windows 上 `Set-Content -Encoding utf8` 和 PowerShell 的
/// `Out-File` 都会写 BOM，直接喂给 `serde_json` 会报「expected value at
/// line 1 column 1」——错误信息完全看不出是 BOM 的问题。
fn read_rich_file(path: &str) -> Result<Value, CliError> {
    let raw = std::fs::read(path).map_err(|e| CliError {
        exit_code: EXIT_USAGE,
        payload: error_payload("file.not_found", &format!("读不到 {path}：{e}")),
    })?;

    // UTF-8 BOM = EF BB BF
    let bytes = if raw.starts_with(&[0xEF, 0xBB, 0xBF]) {
        &raw[3..]
    } else {
        &raw[..]
    };

    let text = String::from_utf8(bytes.to_vec()).map_err(|e| CliError {
        exit_code: EXIT_USAGE,
        payload: error_payload("msg.invalid", &format!("{path} 不是 UTF-8：{e}")),
    })?;

    serde_json::from_str(&text).map_err(|e| CliError {
        exit_code: EXIT_USAGE,
        payload: error_payload("msg.invalid", &format!("{path} 不是合法 JSON：{e}")),
    })
}

// ---------------------------------------------------------------------------
// 富消息状态
// ---------------------------------------------------------------------------

async fn run_state(client: &ApiClient, cmd: StateCommand) -> Result<Value, CliError> {
    match cmd {
        StateCommand::Set { msg, item, value } => {
            let parsed = parse_scalar(&value);
            let body = json!({
                "action": "toggle_item",
                "payload": {"item_id": item, "value": parsed},
            });
            client
                .call(
                    reqwest::Method::POST,
                    &format!("/api/messages/{msg}/state"),
                    None,
                    Some(&body),
                )
                .await
        }
    }
}

/// 把命令行的字符串解析成合适的 JSON 标量。
///
/// `true` / `false` / 整数 → 对应的 JSON 类型；其它一律当字符串。
///
/// 为什么不总是当字符串：`--value true` 期望的是布尔值，如果发成 `"true"`
/// 字符串，服务端存进去的类型就错了，客户端渲染时会被当成文本。
fn parse_scalar(value: &str) -> Value {
    match value {
        "true" => Value::Bool(true),
        "false" => Value::Bool(false),
        "null" => Value::Null,
        other => match other.parse::<i64>() {
            Ok(n) => Value::from(n),
            Err(_) => match other.parse::<f64>() {
                Ok(f) => Value::from(f),
                Err(_) => Value::from(other),
            },
        },
    }
}

// ---------------------------------------------------------------------------
// 好友
// ---------------------------------------------------------------------------

async fn run_friend(client: &ApiClient, cmd: FriendCommand) -> Result<Value, CliError> {
    match cmd {
        FriendCommand::Ls => {
            client
                .call(reqwest::Method::GET, "/api/friends", None, None)
                .await
        }
        FriendCommand::Requests => {
            client
                .call(reqwest::Method::GET, "/api/friends/requests", None, None)
                .await
        }
        FriendCommand::Sent => {
            client
                .call(
                    reqwest::Method::GET,
                    "/api/friends/requests/outgoing",
                    None,
                    None,
                )
                .await
        }
        FriendCommand::Add { target, message } => {
            let to_user_id = resolve_user_id(client, &target).await?;
            client
                .call(
                    reqwest::Method::POST,
                    "/api/friends/requests",
                    None,
                    Some(&json!({"to_user_id": to_user_id, "message": message})),
                )
                .await
        }
        FriendCommand::Accept { id } => {
            client
                .call(
                    reqwest::Method::POST,
                    &format!("/api/friends/requests/{id}/accept"),
                    None,
                    Some(&json!({})),
                )
                .await
        }
        FriendCommand::Reject { id } => {
            client
                .call(
                    reqwest::Method::POST,
                    &format!("/api/friends/requests/{id}/reject"),
                    None,
                    Some(&json!({})),
                )
                .await
        }
        FriendCommand::Remove { target } => {
            let user_id = resolve_user_id(client, &target).await?;
            client
                .call(
                    reqwest::Method::DELETE,
                    &format!("/api/friends/{user_id}"),
                    None,
                    None,
                )
                .await
        }
    }
}

// ---------------------------------------------------------------------------
// 自己的资料
// ---------------------------------------------------------------------------

/// 查或改自己的资料。
///
/// ## 三种模式
///
/// ```text
/// 什么都不传              → GET /api/me，等于 whoami
/// --display-name "新名字"  → PATCH {"display_name": "..."}
/// --avatar ./face.png     → 先 POST /api/files，再 PATCH {"avatar_url": "..."}
/// --clear-avatar          → PATCH {"avatar_url": ""}
/// ```
///
/// ## 为什么头像要分两步（上传 + 设置）
///
/// 平台的图片不是「塞进用户表的一个字段」，而是一个独立的文件对象：
///
/// ```text
/// POST /api/files  →  {id, url, size}   文件存进 files 表，落盘
/// PATCH /api/me    →  users.avatar_url = "/files/<id>"
/// ```
///
/// 这样同一张图可以被多处引用（头像、消息里的图片），删除用户不会连带
/// 删掉图片，而且文件服务可以独立做大小限制、格式校验、缓存。
///
/// 对调用方来说这两步很烦，所以在这里合并成一条命令。
///
/// ## 为什么先上传再改资料
///
/// 反过来的话，如果上传失败，用户名下会留下一个指向不存在文件的
/// `avatar_url`——界面上就是一个永远加载不出来的灰圈。先上传保证了
/// 「能设置的头像一定存在」。
async fn run_me(
    client: &ApiClient,
    display_name: Option<String>,
    avatar: Option<String>,
    clear_avatar: bool,
) -> Result<Value, CliError> {
    // 1. 有头像文件就先上传
    let avatar_url: Option<String> = match avatar {
        Some(path) => {
            let data = std::fs::read(&path).map_err(|e| CliError {
                exit_code: EXIT_USAGE,
                payload: error_payload("file.not_found", &format!("读不到 {path}：{e}")),
            })?;

            let filename = std::path::Path::new(&path)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "avatar".to_string());

            let content_type = guess_content_type(&filename);
            let uploaded = client
                .upload("/api/files", data, content_type, &filename, None)
                .await?;

            // 服务端返回 {id, url, size}，我们只要 url
            let url = uploaded
                .get("url")
                .and_then(|v| v.as_str())
                .ok_or_else(|| CliError {
                    exit_code: EXIT_USAGE,
                    payload: error_payload("file.no_url", "上传成功但响应里没有 url"),
                })?
                .to_string();

            Some(url)
        }
        None => None,
    };

    // 2. 什么都没改就只是查询
    let no_changes = avatar_url.is_none() && !clear_avatar && display_name.is_none();
    if no_changes {
        return client
            .call(reqwest::Method::GET, "/api/me", None, None)
            .await;
    }

    // 3. 组装 PATCH
    let mut body = serde_json::Map::new();
    if let Some(name) = display_name {
        body.insert("display_name".to_string(), json!(name));
    }
    if let Some(url) = avatar_url {
        body.insert("avatar_url".to_string(), json!(url));
    }
    if clear_avatar {
        // 空串是「清空头像」的约定（服务端 validate_avatar_url 认这个）
        body.insert("avatar_url".to_string(), json!(""));
    }

    client
        .call(
            reqwest::Method::PATCH,
            "/api/me",
            None,
            Some(&Value::Object(body)),
        )
        .await
}

// ---------------------------------------------------------------------------
// 文件
// ---------------------------------------------------------------------------

async fn run_file(client: &ApiClient, cmd: FileCommand) -> Result<Value, CliError> {
    match cmd {
        FileCommand::Upload { path } => {
            let data = std::fs::read(&path).map_err(|e| CliError {
                exit_code: EXIT_USAGE,
                payload: error_payload("file.not_found", &format!("读不到 {path}：{e}")),
            })?;

            let filename = std::path::Path::new(&path)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "file".to_string());

            let content_type = guess_content_type(&filename);
            client
                .upload("/api/files", data, content_type, &filename, None)
                .await
        }
    }
}

/// 按扩展名猜 Content-Type。
///
/// 服务端会用魔数校验真实类型，这里只是给一个合理的初值。
fn guess_content_type(filename: &str) -> &'static str {
    let lower = filename.to_lowercase();
    if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else if lower.ends_with(".gif") {
        "image/gif"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else if lower.ends_with(".json") {
        "application/json"
    } else if lower.ends_with(".txt") {
        "text/plain"
    } else {
        "application/octet-stream"
    }
}

// ---------------------------------------------------------------------------
// 偏好
// ---------------------------------------------------------------------------

async fn run_pref(client: &ApiClient, cmd: PrefCommand) -> Result<Value, CliError> {
    match cmd {
        PrefCommand::Set { key, value } => {
            let parsed: Value =
                serde_json::from_str(&value).unwrap_or_else(|_| Value::String(value.clone()));
            client
                .call(
                    reqwest::Method::PUT,
                    &format!("/api/preferences/{key}"),
                    None,
                    Some(&json!({"value": parsed})),
                )
                .await
        }
        PrefCommand::Get { user, key } => match (user, key) {
            // 读别人的：走 agent 专用端点
            (Some(user), Some(key)) => {
                let user_id = resolve_user_id(client, &user).await?;
                client
                    .call(
                        reqwest::Method::GET,
                        &format!("/api/agents/users/{user_id}/preferences/{key}"),
                        None,
                        None,
                    )
                    .await
            }
            (Some(user), None) => {
                let user_id = resolve_user_id(client, &user).await?;
                client
                    .call(
                        reqwest::Method::GET,
                        &format!("/api/agents/users/{user_id}/preferences"),
                        None,
                        None,
                    )
                    .await
            }
            // 读自己的
            (None, Some(key)) => {
                client
                    .call(
                        reqwest::Method::GET,
                        &format!("/api/preferences/{key}"),
                        None,
                        None,
                    )
                    .await
            }
            (None, None) => {
                client
                    .call(reqwest::Method::GET, "/api/preferences", None, None)
                    .await
            }
        },
        PrefCommand::Grant { agent } => {
            let agent_id = resolve_user_id(client, &agent).await?;
            client
                .call(
                    reqwest::Method::POST,
                    "/api/preferences/grants",
                    None,
                    Some(&json!({"agent_id": agent_id})),
                )
                .await
        }
        PrefCommand::Revoke { agent } => {
            let agent_id = resolve_user_id(client, &agent).await?;
            client
                .call(
                    reqwest::Method::DELETE,
                    &format!("/api/preferences/grants/{agent_id}"),
                    None,
                    None,
                )
                .await
        }
        PrefCommand::Grants => {
            client
                .call(reqwest::Method::GET, "/api/preferences/grants", None, None)
                .await
        }
    }
}

// ---------------------------------------------------------------------------
// 用户名 → 用户 ID
// ---------------------------------------------------------------------------

/// 把 `@alice` 或 ID 解析成用户 ID。
///
/// 以 `@` 开头就去查用户；否则原样返回（当作已经是 ID）。
///
/// 为什么要求 `@` 前缀：用户名和显示名在纯文本里长得一样，用户会把显示名
/// 当用户名填。要求 `@` 之后，输入上就有区分，服务端也能明确报
/// `user.handle_needs_at`。
async fn resolve_user_id(client: &ApiClient, target: &str) -> Result<String, CliError> {
    if let Some(handle) = target.strip_prefix('@') {
        let encoded: String =
            percent_encoding::utf8_percent_encode(handle, percent_encoding::NON_ALPHANUMERIC)
                .collect();
        let response = client
            .call(
                reqwest::Method::GET,
                &format!("/api/users/%40{encoded}"),
                None,
                None,
            )
            .await?;
        return response
            .get("user")
            .and_then(|u| u.get("id"))
            .and_then(|id| id.as_str())
            .map(|s| s.to_string())
            .ok_or_else(|| CliError {
                exit_code: EXIT_USAGE,
                payload: error_payload("user.not_found", "响应里没有 user.id"),
            });
    }
    Ok(target.to_string())
}

// ---------------------------------------------------------------------------
// 辅助
// ---------------------------------------------------------------------------

fn error_payload(code: &str, message: &str) -> Map<String, Value> {
    let mut map = Map::new();
    map.insert("code".to_string(), Value::from(code));
    map.insert("message".to_string(), Value::from(message));
    map
}

fn usage_error(code: &str, message: &str) -> CliError {
    CliError {
        exit_code: EXIT_USAGE,
        payload: error_payload(code, message),
    }
}

/// 让编译器确认 `EXIT_OK` 被用到（成功路径由 `run` 返回 `Ok(())`）。
#[allow(dead_code)]
const _: i32 = EXIT_OK;

/// 让 `BTreeMap` 的导入有用处（`emit_json` 内部用它，这里只是避免
/// 编译器因为只在文档注释里提到而报警告）。
#[allow(dead_code)]
fn _btree() -> BTreeMap<String, Value> {
    BTreeMap::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_scalar_handles_types() {
        assert_eq!(parse_scalar("true"), Value::Bool(true));
        assert_eq!(parse_scalar("false"), Value::Bool(false));
        assert_eq!(parse_scalar("null"), Value::Null);
        assert_eq!(parse_scalar("42"), Value::from(42));
        assert_eq!(parse_scalar("-7"), Value::from(-7));
        assert_eq!(parse_scalar("3.5"), Value::from(3.5));
        assert_eq!(parse_scalar("hello"), Value::from("hello"));
        assert_eq!(parse_scalar(""), Value::from(""));
    }

    #[test]
    fn send_body_rejects_multiple_kinds() {
        let err = build_send_body(Some("hi".to_string()), Vec::new(), 0, Some("x.json"), None)
            .unwrap_err();
        assert_eq!(err.payload["code"], "msg.invalid");
    }

    #[test]
    fn send_body_rejects_empty() {
        let err = build_send_body(None, Vec::new(), 0, None, None).unwrap_err();
        assert_eq!(err.payload["code"], "msg.invalid");
    }

    #[test]
    fn send_body_builds_text() {
        let body = build_send_body(Some("你好".to_string()), Vec::new(), 0, None, None).unwrap();
        assert_eq!(body["kind"], "text");
        assert_eq!(body["text"], "你好");
    }

    #[test]
    fn send_body_builds_segments() {
        let body = build_send_body(
            None,
            vec!["a".to_string(), "b".to_string()],
            100,
            None,
            None,
        )
        .unwrap();
        assert_eq!(body["kind"], "text");
        assert_eq!(body["segments"][0]["text"], "a");
        assert_eq!(body["segments"][1]["delay_ms"], 100);
    }

    #[test]
    fn send_body_builds_image() {
        let body = build_send_body(None, Vec::new(), 0, None, Some("f1".to_string())).unwrap();
        assert_eq!(body["kind"], "image");
        assert_eq!(body["file_id"], "f1");
    }

    #[test]
    fn content_type_guess() {
        assert_eq!(guess_content_type("a.PNG"), "image/png");
        assert_eq!(guess_content_type("a.jpeg"), "image/jpeg");
        assert_eq!(guess_content_type("a.webp"), "image/webp");
        assert_eq!(guess_content_type("a.bin"), "application/octet-stream");
    }

    #[test]
    fn rich_file_strips_bom() {
        let dir = std::env::temp_dir().join(format!("chatcli-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("rich.json");

        // 带 BOM 的 UTF-8
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(br#"{"html":"<p>x</p>","css":"","actions":[]}"#);
        std::fs::write(&path, bytes).unwrap();

        let parsed = read_rich_file(path.to_str().unwrap()).unwrap();
        assert_eq!(parsed["html"], "<p>x</p>");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
