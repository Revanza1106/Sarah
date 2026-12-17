use serde::Serialize;

use crate::agent::AgentEvent;

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum SsePayload {
    Session { conversation_id: String },
    Queued { position: usize },
    Delta { text: String },
    Tool { name: String, status: &'static str },
    Done { reason: String },
    Error { code: String, message: String },
}

pub fn to_event(event: &AgentEvent) -> (&'static str, SsePayload) {
    match event {
        AgentEvent::Session { conversation_id } => (
            "session",
            SsePayload::Session { conversation_id: conversation_id.clone() },
        ),
        AgentEvent::Queued { position } => ("queued", SsePayload::Queued { position: *position }),
        AgentEvent::Delta { text } => ("delta", SsePayload::Delta { text: text.clone() }),
        AgentEvent::ToolStart { name } => (
            "tool_start",
            SsePayload::Tool { name: name.clone(), status: "mulai" },
        ),
        AgentEvent::ToolEnd { name, ok } => (
            "tool_end",
            SsePayload::Tool {
                name: name.clone(),
                status: if *ok { "selesai" } else { "gagal" },
            },
        ),
        AgentEvent::Done { reason } => ("done", SsePayload::Done { reason: reason.clone() }),
        AgentEvent::Error { code, message } => (
            "error",
            SsePayload::Error { code: code.clone(), message: message.clone() },
        ),
    }
}
