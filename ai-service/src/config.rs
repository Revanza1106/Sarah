use std::time::Duration;

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("environment variable {0} wajib diisi")]
    Missing(String),
    #[error("environment variable {0} tidak valid: {1}")]
    Invalid(String, String),
}

#[derive(Debug, Clone)]
pub struct Config {
    pub bind_addr: String,

    pub ollama_url: String,
    pub ollama_api_key: String,
    pub ollama_model: String,
    pub num_ctx: u32,
    pub temperature: f32,
    pub keep_alive: String,

    pub connect_timeout: Duration,
    pub message_timeout: Duration,
    pub tool_timeout: Duration,

    pub max_agent_iterations: usize,
    pub max_tool_result_bytes: usize,
    pub max_history_tokens: usize,

    pub max_concurrent_llm: usize,
    pub max_streams_per_user: usize,
    pub max_queue_depth: usize,

    pub laravel_internal_url: String,
    pub laravel_service_token: String,
    pub jwt_secret: String,

    pub connectors_path: String,

    pub dev_tools_enabled: bool,
    pub static_dir: String,

    /// Default awal 0.75 ternyata terlalu ketat: skor sungguhan dari suara
    /// yang benar-benar cocok (lewat mic browser + kompresi webm/opus +
    /// jendela 6 detik) terukur di kisaran 0.55-0.69, jauh di bawah angka
    /// riset lab yang jadi acuan awal. Diturunkan ke 0.55 berdasarkan
    /// pengukuran nyata ini -- kalibrasi ulang kalau ada data lebih banyak.
    pub speaker_match_threshold: f32,

    /// Path file penyimpanan profil suara. Wajib menunjuk ke direktori yang
    /// di-mount dari host (lihat docker-compose.yml), karena filesystem
    /// container sendiri ikut dibuang saat container dibuat ulang.
    pub voice_profiles_path: String,
}

fn req(key: &str) -> Result<String, ConfigError> {
    match std::env::var(key) {
        Ok(v) if !v.trim().is_empty() => Ok(v),
        _ => Err(ConfigError::Missing(key.to_string())),
    }
}

fn opt<T>(key: &str, default: T) -> Result<T, ConfigError>
where
    T: std::str::FromStr,
    T::Err: std::fmt::Display,
{
    match std::env::var(key) {
        Ok(v) if !v.trim().is_empty() => v
            .trim()
            .parse::<T>()
            .map_err(|e| ConfigError::Invalid(key.to_string(), e.to_string())),
        _ => Ok(default),
    }
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        let ollama_url = req("OLLAMA_URL")?.trim_end_matches('/').to_string();
        if !ollama_url.starts_with("https://") {
            return Err(ConfigError::Invalid(
                "OLLAMA_URL".into(),
                "wajib memakai https".into(),
            ));
        }

        Ok(Self {
            bind_addr: opt("BIND_ADDR", "0.0.0.0:8080".to_string())?,

            ollama_url,
            ollama_api_key: req("OLLAMA_API_KEY")?,
            ollama_model: req("OLLAMA_MODEL")?,
            num_ctx: opt("LLM_NUM_CTX", 8192u32)?,
            temperature: opt("LLM_TEMPERATURE", 0.2f32)?,
            keep_alive: opt("LLM_KEEP_ALIVE", "1h".to_string())?,

            connect_timeout: Duration::from_secs(opt("LLM_CONNECT_TIMEOUT_SECS", 10u64)?),
            message_timeout: Duration::from_secs(opt("MESSAGE_TIMEOUT_SECS", 120u64)?),
            tool_timeout: Duration::from_secs(opt("TOOL_TIMEOUT_SECS", 10u64)?),

            max_agent_iterations: opt("MAX_AGENT_ITERATIONS", 5usize)?,
            max_tool_result_bytes: opt("MAX_TOOL_RESULT_BYTES", 4096usize)?,
            max_history_tokens: opt("MAX_HISTORY_TOKENS", 6000usize)?,

            max_concurrent_llm: opt("MAX_CONCURRENT_LLM", 2usize)?,
            max_streams_per_user: opt("MAX_STREAMS_PER_USER", 2usize)?,
            max_queue_depth: opt("MAX_QUEUE_DEPTH", 32usize)?,

            laravel_internal_url: req("LARAVEL_INTERNAL_URL")?
                .trim_end_matches('/')
                .to_string(),
            laravel_service_token: req("LARAVEL_SERVICE_TOKEN")?,
            jwt_secret: req("JWT_SECRET")?,

            connectors_path: opt("CONNECTORS_PATH", "connectors".to_string())?,

            dev_tools_enabled: opt("DEV_TOOLS_ENABLED", false)?,
            static_dir: opt("STATIC_DIR", "static".to_string())?,
            speaker_match_threshold: opt("SPEAKER_MATCH_THRESHOLD", 0.55f32)?,
            voice_profiles_path: opt(
                "VOICE_PROFILES_PATH",
                "data/voice_profiles.json".to_string(),
            )?,
        })
    }
}
