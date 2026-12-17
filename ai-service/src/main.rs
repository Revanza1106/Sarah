mod agent;
mod config;
mod error;
mod http;
mod llm;
mod queue;
mod store;
mod tools;
mod voice;

use std::sync::Arc;

use tower_http::catch_panic::CatchPanicLayer;
use tower_http::trace::TraceLayer;
use tracing_subscriber::EnvFilter;

use crate::agent::Agent;
use crate::config::Config;
use crate::http::AppState;
use crate::llm::LlmClient;
use crate::queue::Admission;
use crate::store::InMemoryStore;
use crate::voice::VoiceStore;
use crate::tools::{Registry, ToolExecutor};

const SYSTEM_PROMPT: &str = include_str!("../prompts/system_id.txt");

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenvy::dotenv().ok();

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("info,cms_ai_service=debug")),
        )
        .init();

    let cfg = Arc::new(Config::from_env()?);
    tracing::info!(
        model = %cfg.ollama_model,
        slots = cfg.max_concurrent_llm,
        "konfigurasi dimuat"
    );

    let registry = Arc::new(Registry::load(&cfg.connectors_path)?);
    tracing::info!(tools = ?registry.names(), "connector dimuat");

    let llm = Arc::new(LlmClient::new(cfg.clone())?);
    let executor = Arc::new(ToolExecutor::new(cfg.clone())?);
    let admission = Arc::new(Admission::new(
        cfg.max_concurrent_llm,
        cfg.max_streams_per_user,
        cfg.max_queue_depth,
    ));

    let agent = Arc::new(Agent {
        cfg: cfg.clone(),
        llm,
        registry: registry.clone(),
        tools: executor,
        admission: admission.clone(),
    });

    let state = AppState {
        cfg: cfg.clone(),
        agent,
        registry,
        admission,
        store: Arc::new(InMemoryStore::new()),
        system_prompt: Arc::new(SYSTEM_PROMPT.to_string()),
        voice: Arc::new(VoiceStore::new(Some(cfg.voice_profiles_path.clone().into()))),
    };

    let app = http::router(state)
        .layer(CatchPanicLayer::new())
        .layer(TraceLayer::new_for_http());

    let listener = tokio::net::TcpListener::bind(&cfg.bind_addr).await?;
    tracing::info!(addr = %cfg.bind_addr, "service berjalan");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c().await.ok();
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }
    tracing::info!("sinyal berhenti diterima, menutup service");
}
