use std::collections::HashMap;
use std::sync::Arc;

use tokio::sync::RwLock;

use crate::llm::types::Message;

#[async_trait::async_trait]
pub trait HistoryStore: Send + Sync {
    async fn load(&self, conversation_id: &str, user_id: &str) -> Vec<Message>;
    async fn save(&self, conversation_id: &str, user_id: &str, messages: Vec<Message>);
}

#[derive(Default)]
pub struct InMemoryStore {
    data: Arc<RwLock<HashMap<String, Vec<Message>>>>,
}

impl InMemoryStore {
    pub fn new() -> Self {
        Self::default()
    }

    fn key(conversation_id: &str, user_id: &str) -> String {
        format!("{user_id}:{conversation_id}")
    }
}

#[async_trait::async_trait]
impl HistoryStore for InMemoryStore {
    async fn load(&self, conversation_id: &str, user_id: &str) -> Vec<Message> {
        self.data
            .read()
            .await
            .get(&Self::key(conversation_id, user_id))
            .cloned()
            .unwrap_or_default()
    }

    async fn save(&self, conversation_id: &str, user_id: &str, messages: Vec<Message>) {
        self.data
            .write()
            .await
            .insert(Self::key(conversation_id, user_id), messages);
    }
}
