use std::convert::Infallible;
use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::Sse;
use axum::response::sse::{Event, KeepAlive};
use axum::routing::{get, post};
use axum::Router;
use futures_util::{Stream, StreamExt};
use serde::Deserialize;
use serde_json::json;

use crate::agent::{Agent, AgentEvent};
use crate::config::Config;
use crate::error::AppError;
use crate::http::auth;
use crate::http::sse::to_event;
use crate::llm::types::Message;
use crate::queue::Admission;
use crate::store::HistoryStore;
use crate::tools::Registry;

#[derive(Clone)]
pub struct AppState {
    pub cfg: Arc<Config>,
    pub agent: Arc<Agent>,
    pub registry: Arc<Registry>,
    pub admission: Arc<Admission>,
    pub store: Arc<dyn HistoryStore>,
    pub system_prompt: Arc<String>,
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/ai/chat", post(chat))
        .route("/ai/health", get(health))
        .with_state(state)
}

#[derive(Debug, Deserialize)]
pub struct ChatBody {
    pub message: String,
    #[serde(default)]
    pub conversation_id: Option<String>,
}

async fn health(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(json!({
        "status": "ok",
        "model": state.cfg.ollama_model,
        "tools": state.registry.len(),
        "queue": {
            "waiting": state.admission.waiting(),
            "free_slots": state.admission.free_slots(),
            "total_slots": state.admission.total_slots(),
        }
    }))
}

async fn chat(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ChatBody>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, AppError> {
    let user = auth::verify(&headers, &state.cfg.jwt_secret)?;

    if body.message.trim().is_empty() {
        return Err(AppError::InvalidArguments("pesan kosong".into()));
    }

    let guard = state.admission.begin_stream(&user.user_id).await?;

    let conversation_id = body
        .conversation_id
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());

    let mut messages = state.store.load(&conversation_id, &user.user_id).await;
    if messages.is_empty() {
        messages.push(Message::system(state.system_prompt.as_str()));
    }
    messages.push(Message::user(body.message));

    let agent = state.agent.clone();
    let store = state.store.clone();
    let timeout = state.cfg.message_timeout;
    let user_id = user.user_id.clone();
    let history_seed = messages.clone();

    let events = async_stream::stream! {
        let _guard = guard;

        // Klien butuh ID ini untuk melanjutkan percakapan di pesan berikutnya.
        yield AgentEvent::Session { conversation_id: conversation_id.clone() };

        let inner = agent.run(history_seed.clone(), user);
        futures_util::pin_mut!(inner);

        let mut answer = String::new();
        let deadline = tokio::time::Instant::now() + timeout;

        loop {
            let next = tokio::time::timeout_at(deadline, inner.next()).await;
            match next {
                Err(_) => {
                    tracing::warn!(user = %user_id, "pesan melewati batas waktu");
                    yield AgentEvent::Error {
                        code: AppError::Timeout.code().to_string(),
                        message: AppError::Timeout.user_message().to_string(),
                    };
                    break;
                }
                Ok(None) => break,
                Ok(Some(event)) => {
                    if let AgentEvent::Delta { text } = &event {
                        answer.push_str(text);
                    }
                    let finished = matches!(event, AgentEvent::Done { .. });
                    yield event;
                    if finished {
                        break;
                    }
                }
            }
        }

        if !answer.is_empty() {
            let mut saved = history_seed;
            saved.push(Message { role: "assistant".into(), content: answer, tool_calls: None, tool_name: None });
            store.save(&conversation_id, &user_id, saved).await;
        }
    };

    let sse = events.map(|event| {
        let (name, payload) = to_event(&event);
        Ok(Event::default()
            .event(name)
            .data(serde_json::to_string(&payload).unwrap_or_else(|_| "{}".into())))
    });

    Ok(Sse::new(sse).keep_alive(KeepAlive::default()))
}
