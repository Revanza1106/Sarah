use std::sync::Arc;

use async_stream::stream;
use futures_util::{Stream, StreamExt};

use crate::agent::history;
use crate::config::Config;
use crate::error::AppError;
use crate::http::auth::UserContext;
use crate::llm::LlmClient;
use crate::llm::types::{Message, ToolCall};
use crate::queue::Admission;
use crate::tools::registry::Registry;
use crate::tools::{ToolExecutor, validate};

#[derive(Debug, Clone)]
pub enum AgentEvent {
    Session { conversation_id: String },
    Queued { position: usize },
    Delta { text: String },
    ToolStart { name: String },
    ToolEnd { name: String, ok: bool },
    Done { reason: String },
    Error { code: String, message: String },
}

pub struct Agent {
    pub cfg: Arc<Config>,
    pub llm: Arc<LlmClient>,
    pub registry: Arc<Registry>,
    pub tools: Arc<ToolExecutor>,
    pub admission: Arc<Admission>,
}

impl Agent {

    pub fn run(
        self: Arc<Self>,
        mut messages: Vec<Message>,
        user: UserContext,
    ) -> impl Stream<Item = AgentEvent> {
        stream! {
            let tool_defs = self.registry.defs_for(&user.allowed_tools);

            for iteration in 1..=self.cfg.max_agent_iterations {
                let position = self.admission.queue_position();
                if position > 0 {
                    yield AgentEvent::Queued { position };
                }
                let permit = match self.admission.acquire_llm().await {
                    Ok(p) => p,
                    Err(e) => {
                        yield error_event(e);
                        return;
                    }
                };

                let trimmed = history::trim(messages.clone(), self.cfg.max_history_tokens);
                let defs = if tool_defs.is_empty() { None } else { Some(tool_defs.clone()) };

                let stream = match self.llm.chat_stream(trimmed, defs).await {
                    Ok(s) => s,
                    Err(e) => {
                        drop(permit);
                        yield error_event(AppError::from(e));
                        return;
                    }
                };

                let mut content = String::new();
                let mut calls: Vec<ToolCall> = Vec::new();
                let mut reason = "stop".to_string();
                let mut failed: Option<AppError> = None;

                futures_util::pin_mut!(stream);
                while let Some(item) = stream.next().await {
                    match item {
                        Ok(chunk) => {
                            if let Some(msg) = chunk.message {
                                if !msg.content.is_empty() {
                                    content.push_str(&msg.content);
                                    yield AgentEvent::Delta { text: msg.content };
                                }
                                if let Some(mut tc) = msg.tool_calls {
                                    calls.append(&mut tc);
                                }
                            }
                            if chunk.done {
                                if let Some(r) = chunk.done_reason {
                                    reason = r;
                                }
                                tracing::debug!(
                                    iteration,
                                    tokens = chunk.eval_count.unwrap_or(0),
                                    reason = %reason,
                                    "iterasi LLM selesai"
                                );
                            }
                        }
                        Err(e) => {
                            failed = Some(AppError::from(e));
                            break;
                        }
                    }
                }
                drop(permit);

                if let Some(e) = failed {
                    yield error_event(e);
                    return;
                }

                if calls.is_empty() {
                    yield AgentEvent::Done { reason };
                    return;
                }

                messages.push(Message::assistant_tool_calls(content, calls.clone()));

                for call in calls {
                    let name = call.function.name.clone();
                    yield AgentEvent::ToolStart { name: name.clone() };

                    let result = self.run_one_tool(&call, &user).await;
                    let (ok, payload) = match result {
                        Ok(body) => (true, body),
                        Err(e) => {
                            tracing::warn!(tool = %name, error = %e, "tool gagal");
                            (
                                false,
                                serde_json::json!({
                                    "error": e.code(),
                                    "message": e.user_message()
                                })
                                .to_string(),
                            )
                        }
                    };

                    yield AgentEvent::ToolEnd { name: name.clone(), ok };
                    messages.push(Message::tool_result(name, payload));
                }

                if iteration == self.cfg.max_agent_iterations {
                    tracing::warn!(
                        iterations = iteration,
                        "batas iterasi agent loop tercapai"
                    );
                    yield AgentEvent::Done { reason: "max_iterations".into() };
                    return;
                }
            }
        }
    }

    async fn run_one_tool(
        &self,
        call: &ToolCall,
        user: &UserContext,
    ) -> Result<String, AppError> {
        let name = &call.function.name;

        let spec = self
            .registry
            .get(name)
            .ok_or_else(|| AppError::UnknownTool(name.clone()))?;

        if !user.allowed_tools.iter().any(|t| t == name) {
            return Err(AppError::ToolForbidden(name.clone()));
        }

        tracing::debug!(
            tool = %name,
            connector = %spec.connector,
            description = %spec.description,
            "menjalankan tool"
        );

        if spec.confirm {
            tracing::info!(tool = %name, "tool sensitif, menunggu konfirmasi di sisi CMS");
        }

        validate::validate(&call.function.arguments, &spec.parameters)
            .map_err(|e| AppError::InvalidArguments(e.to_string()))?;

        self.tools
            .execute(spec, &call.function.arguments, user)
            .await
    }
}

fn error_event(e: AppError) -> AgentEvent {
    AgentEvent::Error {
        code: e.code().to_string(),
        message: e.user_message().to_string(),
    }
}
