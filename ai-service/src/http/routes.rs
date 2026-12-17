use std::convert::Infallible;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::Sse;
use axum::response::sse::{Event, KeepAlive};
use axum::routing::{delete, get, post};
use axum::Router;
use futures_util::{Stream, StreamExt};
use serde::Deserialize;
use serde_json::json;
use tower_http::services::ServeDir;

use crate::agent::{Agent, AgentEvent};
use crate::config::Config;
use crate::error::AppError;
use crate::http::auth;
use crate::http::sse::to_event;
use crate::llm::types::Message;
use crate::queue::Admission;
use crate::store::HistoryStore;
use crate::tools::Registry;
use crate::voice::{EMBEDDING_DIM, VoiceStore};

#[derive(Clone)]
pub struct AppState {
    pub cfg: Arc<Config>,
    pub agent: Arc<Agent>,
    pub registry: Arc<Registry>,
    pub admission: Arc<Admission>,
    pub store: Arc<dyn HistoryStore>,
    pub system_prompt: Arc<String>,
    pub voice: Arc<VoiceStore>,
}

pub fn router(state: AppState) -> Router {
    let mut router = Router::new()
        .route("/ai/chat", post(chat))
        .route("/ai/health", get(health));

    // Dev tools: halaman uji coba di / dan penerbit token di /ai/dev-token.
    // Wajib mati di luar lingkungan lokal (lihat DEV_TOOLS_ENABLED).
    if state.cfg.dev_tools_enabled {
        tracing::warn!(
            "DEV_TOOLS_ENABLED=true: halaman uji coba dan /ai/dev-token aktif. \
             Jangan nyalakan ini di produksi."
        );
        router = router
            .route("/ai/dev-token", post(dev_token))
            .route("/ai/voice/enroll", post(voice_enroll))
            .route("/ai/voice/profiles", get(voice_list_profiles))
            .route("/ai/voice/profiles/{user_id}", delete(voice_delete_profile))
            .route("/ai/voice/identify", post(voice_identify))
            .fallback_service(ServeDir::new(&state.cfg.static_dir));
    }

    router.with_state(state)
}

#[derive(Debug, Deserialize)]
pub struct DevTokenBody {
    pub user_id: String,
    #[serde(default)]
    pub tools: Vec<String>,
}

/// Hanya aktif saat DEV_TOOLS_ENABLED=true. Menerbitkan token chat sendiri
/// untuk dipakai halaman uji coba, supaya tester tidak perlu curl manual.
/// Di produksi, Laravel yang menerbitkan token setelah login CMS sungguhan.
async fn dev_token(
    State(state): State<AppState>,
    Json(body): Json<DevTokenBody>,
) -> Result<Json<serde_json::Value>, AppError> {
    if !state.cfg.dev_tools_enabled {
        return Err(AppError::Unauthorized);
    }
    if body.user_id.trim().is_empty() {
        return Err(AppError::InvalidArguments("user_id kosong".into()));
    }

    // Semua tool terdaftar ditawarkan supaya tester bisa mencoba apa saja,
    // tidak mencerminkan otorisasi produksi yang sesungguhnya.
    let tools = if body.tools.is_empty() {
        state.registry.names().into_iter().map(String::from).collect()
    } else {
        body.tools
    };

    let token = auth::mint(&body.user_id, tools, &state.cfg.jwt_secret, 3600)?;
    Ok(Json(json!({ "token": token, "expires_in": 3600 })))
}

// ---------- Pengenalan suara (dev-only, lihat voice.rs) ----------
//
// Ini personalisasi ("Sarah menyapa Anda sebagai Revan"), bukan otorisasi.
// Semua tool execution tetap lewat token chat + Laravel seperti biasa.

#[derive(Debug, Deserialize)]
pub struct VoiceEnrollBody {
    pub user_id: String,
    pub name: String,
    pub embeddings: Vec<Vec<f32>>,
}

async fn voice_enroll(
    State(state): State<AppState>,
    Json(body): Json<VoiceEnrollBody>,
) -> Result<Json<serde_json::Value>, AppError> {
    if !state.cfg.dev_tools_enabled {
        return Err(AppError::Unauthorized);
    }
    state
        .voice
        .enroll(body.user_id.clone(), body.name.clone(), body.embeddings)
        .await
        .map_err(|e| AppError::InvalidArguments(e.to_string()))?;
    Ok(Json(json!({ "ok": true, "user_id": body.user_id, "name": body.name })))
}

/// Daftar profil TANPA embedding-nya -- vektor biometrik tidak pernah
/// dikirim balik ke klien begitu tersimpan.
async fn voice_list_profiles(State(state): State<AppState>) -> Result<Json<serde_json::Value>, AppError> {
    if !state.cfg.dev_tools_enabled {
        return Err(AppError::Unauthorized);
    }
    let out: Vec<_> = state
        .voice
        .list()
        .await
        .into_iter()
        .map(|p| json!({ "user_id": p.user_id, "name": p.name, "sample_count": p.embeddings.len() }))
        .collect();
    Ok(Json(json!({ "profiles": out })))
}

async fn voice_delete_profile(
    State(state): State<AppState>,
    Path(user_id): Path<String>,
) -> Result<Json<serde_json::Value>, AppError> {
    if !state.cfg.dev_tools_enabled {
        return Err(AppError::Unauthorized);
    }
    let deleted = state.voice.delete(&user_id).await;
    Ok(Json(json!({ "deleted": deleted })))
}

#[derive(Debug, Deserialize)]
pub struct VoiceIdentifyBody {
    pub embedding: Vec<f32>,
}

/// Endpoint debug untuk halaman uji coba: menampilkan skor kecocokan tanpa
/// memengaruhi apa pun. Enforcement yang sesungguhnya ("tolak kalau tidak
/// dikenal") ada di handler chat(), bukan di sini.
async fn voice_identify(
    State(state): State<AppState>,
    Json(body): Json<VoiceIdentifyBody>,
) -> Result<Json<serde_json::Value>, AppError> {
    if !state.cfg.dev_tools_enabled {
        return Err(AppError::Unauthorized);
    }
    if body.embedding.len() != EMBEDDING_DIM {
        return Err(AppError::InvalidArguments(format!(
            "embedding harus berdimensi {EMBEDDING_DIM}"
        )));
    }
    match state.voice.best_match(&body.embedding).await {
        Some(m) => Ok(Json(json!({
            "matched": m.score >= state.cfg.speaker_match_threshold,
            "user_id": m.user_id,
            "name": m.name,
            "score": m.score,
        }))),
        None => Ok(Json(json!({ "matched": false, "score": 0.0 }))),
    }
}

#[derive(Debug, Deserialize)]
pub struct ChatBody {
    pub message: String,
    #[serde(default)]
    pub conversation_id: Option<String>,
    /// Opsional, dev-only: embedding suara dari halaman uji coba. Kalau ada
    /// dan tidak cocok profil mana pun, request ditolak -- tapi hanya jika
    /// DEV_TOOLS_ENABLED, sehingga integrasi produksi (yang tidak pernah
    /// mengirim field ini) tidak terpengaruh sama sekali.
    #[serde(default)]
    pub speaker_embedding: Option<Vec<f32>>,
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
    Json(mut body): Json<ChatBody>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, AppError> {
    let user = auth::verify(&headers, &state.cfg.jwt_secret)?;

    if body.message.trim().is_empty() {
        return Err(AppError::InvalidArguments("pesan kosong".into()));
    }

    // Pengenalan suara (dev-only): kalau klien menyertakan embedding dan
    // DEV_TOOLS_ENABLED aktif, pesan ditolak sebelum menyentuh antrean atau
    // LLM kalau suaranya tidak dikenali -- sesuai permintaan "Sarah cuma
    // melayani suara terdaftar". Dicek paling awal karena ini pemeriksaan
    // murah dan menghindari pemborosan slot LLM untuk suara yang ditolak.
    let mut speaker_name: Option<String> = None;
    if state.cfg.dev_tools_enabled {
        if let Some(embedding) = body.speaker_embedding.take() {
            if embedding.len() != EMBEDDING_DIM {
                return Err(AppError::InvalidArguments(format!(
                    "speaker_embedding harus berdimensi {EMBEDDING_DIM}"
                )));
            }
            match state.voice.best_match(&embedding).await {
                Some(m) if m.score >= state.cfg.speaker_match_threshold => {
                    tracing::info!(
                        name = %m.name, score = m.score,
                        threshold = state.cfg.speaker_match_threshold,
                        "suara dikenali"
                    );
                    speaker_name = Some(m.name);
                }
                Some(m) => {
                    tracing::info!(
                        closest = %m.name, score = m.score,
                        threshold = state.cfg.speaker_match_threshold,
                        "suara tidak dikenali: di bawah ambang batas"
                    );
                    return Err(AppError::SpeakerUnknown);
                }
                None => {
                    tracing::info!("suara tidak dikenali: belum ada profil terdaftar");
                    return Err(AppError::SpeakerUnknown);
                }
            }
        }
    }

    let guard = state.admission.begin_stream(&user.user_id).await?;

    let conversation_id = body
        .conversation_id
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());

    let mut messages = state.store.load(&conversation_id, &user.user_id).await;
    if messages.is_empty() {
        messages.push(Message::system(state.system_prompt.as_str()));
    }
    if let Some(name) = &speaker_name {
        // Konteks per giliran, bukan pengganti system prompt: ikut tersimpan
        // ke riwayat sebagai jejak siapa yang bicara di titik ini.
        messages.push(Message::system(format!(
            "Pembicara saat ini teridentifikasi sebagai: {name}."
        )));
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
