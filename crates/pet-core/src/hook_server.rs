use crate::model::{
    map_tool_name, now_ms, ActivityKind, AgentSource, JumpTarget, RoleId, StatusUpdate, ToolHint,
    WorkState,
};
use serde::Deserialize;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

const MAX_BODY_BYTES: usize = 16 * 1024;

#[derive(Debug, Deserialize)]
pub struct HookEventPayload {
    pub source: String,
    pub role: Option<String>,
    pub event: String,
    pub tool: Option<String>,
    pub detail: Option<String>,
    pub thread_id: Option<String>,
    pub model: Option<String>,
}

pub struct HookServerHandle {
    pub port: u16,
    stop: Arc<AtomicBool>,
    join: Option<thread::JoinHandle<()>>,
}

impl Drop for HookServerHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Poke listener to break out of accept().
        let _ = TcpStream::connect_timeout(
            &std::net::SocketAddr::from(([127, 0, 0, 1], self.port)),
            Duration::from_millis(50),
        );
        if let Some(h) = self.join.take() {
            let _ = h.join();
        }
    }
}

pub fn start_hook_server(port: u16, tx: Sender<StatusUpdate>) -> Result<HookServerHandle, String> {
    let listener = TcpListener::bind(("127.0.0.1", port))
        .map_err(|e| format!("failed to bind hook server on 127.0.0.1:{port}: {e}"))?;
    let actual_port = listener
        .local_addr()
        .map_err(|e| format!("failed to read local_addr: {e}"))?
        .port();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_flag = stop.clone();

    let join = thread::Builder::new()
        .name("pet-hook-server".into())
        .spawn(move || {
            for incoming in listener.incoming() {
                if stop_flag.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(mut stream) = incoming else {
                    continue;
                };
                let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
                let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
                handle_connection(&mut stream, &tx);
            }
        })
        .map_err(|e| format!("failed to spawn hook server thread: {e}"))?;

    Ok(HookServerHandle {
        port: actual_port,
        stop,
        join: Some(join),
    })
}

fn handle_connection(stream: &mut TcpStream, tx: &Sender<StatusUpdate>) {
    let mut buf = Vec::with_capacity(2048);
    let mut chunk = [0u8; 1024];
    let mut header_end: Option<usize> = None;
    let mut content_length: usize = 0;

    loop {
        if buf.len() > MAX_BODY_BYTES + 4096 {
            respond(stream, 413, r#"{"ok":false,"error":"payload too large"}"#);
            return;
        }
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if header_end.is_none() {
                    if let Some(pos) = find_subslice(&buf, b"\r\n\r\n") {
                        header_end = Some(pos + 4);
                        let headers = String::from_utf8_lossy(&buf[..pos]);
                        for line in headers.lines().skip(1) {
                            if let Some((k, v)) = line.split_once(':') {
                                if k.trim().eq_ignore_ascii_case("content-length") {
                                    content_length = v.trim().parse::<usize>().unwrap_or(0);
                                    if content_length > MAX_BODY_BYTES {
                                        respond(
                                            stream,
                                            413,
                                            r#"{"ok":false,"error":"payload too large"}"#,
                                        );
                                        return;
                                    }
                                }
                            }
                        }
                    }
                }
                if let Some(start) = header_end {
                    if buf.len() >= start + content_length {
                        break;
                    }
                }
            }
            Err(_) => break,
        }
    }

    let Some(body_start) = header_end else {
        respond(stream, 400, r#"{"ok":false,"error":"bad request"}"#);
        return;
    };

    let head = String::from_utf8_lossy(&buf[..body_start]);
    let request_line = head.lines().next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("");

    match (method, path) {
        ("GET", "/health") => {
            respond(
                stream,
                200,
                concat!(r#"{"ok":true,"version":""#, env!("CARGO_PKG_VERSION"), r#""}"#),
            );
        }
        ("POST", "/event") => {
            let body_end = (body_start + content_length).min(buf.len());
            let body = &buf[body_start..body_end];
            match serde_json::from_slice::<HookEventPayload>(body) {
                Ok(payload) => match payload_to_update(payload) {
                    Some(update) => {
                        let _ = tx.send(update);
                        respond(stream, 200, r#"{"ok":true}"#);
                    }
                    None => respond(stream, 400, r#"{"ok":false,"error":"unknown source/event"}"#),
                },
                Err(_) => respond(stream, 400, r#"{"ok":false,"error":"invalid json"}"#),
            }
        }
        _ => respond(stream, 404, r#"{"ok":false,"error":"not found"}"#),
    }
}

fn respond(stream: &mut TcpStream, status: u16, json: &str) {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        413 => "Payload Too Large",
        _ => "Error",
    };
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json}",
        json.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

pub fn payload_to_update(p: HookEventPayload) -> Option<StatusUpdate> {
    let source = match p.source.trim().to_ascii_lowercase().as_str() {
        "antigravity" | "agy" => AgentSource::Antigravity,
        "codex" | "openai" => AgentSource::Codex,
        "dsh" | "deepseek" | "deepseek_harness" => AgentSource::Dsh,
        "claude_code" | "claude" => AgentSource::ClaudeCode,
        "orca" => AgentSource::Orca,
        _ => return None,
    };

    let role = p
        .role
        .as_deref()
        .and_then(RoleId::from_key)
        .unwrap_or_else(|| infer_role(source, p.model.as_deref()));

    let state = match p.event.trim().to_ascii_lowercase().as_str() {
        "session_start" | "idle" => WorkState::Idle,
        "thinking" => WorkState::Working {
            activity: ActivityKind::Thinking,
        },
        "tool_start" => match p.tool.as_deref().and_then(map_tool_name) {
            Some(ToolHint::Waiting) => WorkState::Waiting,
            Some(ToolHint::Activity(activity)) => WorkState::Working { activity },
            None => WorkState::Working {
                activity: ActivityKind::Thinking,
            },
        },
        "tool_end" => WorkState::Working {
            activity: ActivityKind::Thinking,
        },
        "running" => WorkState::Working {
            activity: ActivityKind::Running,
        },
        "drawing" => WorkState::Working {
            activity: ActivityKind::Drawing,
        },
        "compact" | "compacting" | "pre_compact" => WorkState::Working {
            activity: ActivityKind::Compacting,
        },
        "waiting" | "ask" => WorkState::Waiting,
        "error" | "failed" => WorkState::Failed,
        "update" => WorkState::Update,
        "done" | "stop" => WorkState::Done {
            reply_key: Some(format!("{}:{}", source.display_name(), now_ms() / 1000)),
            unread: None,
        },
        _ => return None,
    };

    let jump = match (source, p.thread_id) {
        (AgentSource::Codex, Some(tid)) if !tid.trim().is_empty() => {
            Some(JumpTarget::CodexThread { thread_id: tid })
        }
        _ => Some(JumpTarget::NativeApp(source.app_kind())),
    };

    let detail = p
        .detail
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| match &p.tool {
            Some(t) if !t.trim().is_empty() => format!("{} · {}", source.display_name(), t.trim()),
            _ => source.display_name().to_string(),
        });

    Some(StatusUpdate {
        role,
        source,
        state,
        detail,
        jump,
        timestamp_ms: now_ms(),
    })
}

fn infer_role(source: AgentSource, model: Option<&str>) -> RoleId {
    match source {
        AgentSource::Antigravity => {
            if let Some(m) = model {
                let lower = m.to_ascii_lowercase();
                if lower.contains("claude")
                    || lower.contains("anthropic")
                    || lower.contains("sonnet")
                    || lower.contains("opus")
                    || lower.contains("haiku")
                {
                    return RoleId::Claude;
                }
                if lower.contains("deepseek") {
                    return RoleId::DeepSeek;
                }
                if lower.contains("gpt") || lower.contains("codex") || lower.contains("openai") {
                    return RoleId::Gpt;
                }
            }
            RoleId::Gemini
        }
        AgentSource::Codex => RoleId::Gpt,
        AgentSource::Dsh => RoleId::DeepSeek,
        AgentSource::ClaudeCode => RoleId::Claude,
        AgentSource::Orca => RoleId::Gpt,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn hook_server_round_trip_event_and_health() {
        let (tx, rx) = mpsc::channel();
        let server = start_hook_server(0, tx).expect("start server");

        let mut health = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
        health
            .write_all(b"GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
            .unwrap();
        let mut resp = String::new();
        health.read_to_string(&mut resp).unwrap();
        assert!(resp.contains("200 OK"));
        assert!(resp.contains("\"ok\":true"));

        let body = r#"{"source":"antigravity","event":"tool_start","tool":"edit_file"}"#;
        let req = format!(
            "POST /event HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        let mut client = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
        client.write_all(req.as_bytes()).unwrap();
        let mut ev_resp = String::new();
        client.read_to_string(&mut ev_resp).unwrap();
        assert!(ev_resp.contains("200 OK"));

        let upd = rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert_eq!(upd.role, RoleId::Gemini);
        assert_eq!(upd.source, AgentSource::Antigravity);
        assert_eq!(
            upd.state,
            WorkState::Working {
                activity: ActivityKind::Writing
            }
        );
    }

    #[test]
    fn antigravity_claude_model_routes_to_claude_role() {
        for model in ["Claude Sonnet 4.6", "Sonnet 4.6", "Opus 4.6", "haiku"] {
            let upd = payload_to_update(HookEventPayload {
                source: "antigravity".into(),
                role: None,
                event: "thinking".into(),
                tool: None,
                detail: None,
                thread_id: None,
                model: Some(model.into()),
            })
            .unwrap();
            assert_eq!(upd.role, RoleId::Claude, "model={model}");
        }
    }
}
