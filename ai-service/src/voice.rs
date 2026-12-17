use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;

pub const EMBEDDING_DIM: usize = 512;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoiceProfile {
    pub user_id: String,
    pub name: String,
    pub embeddings: Vec<Vec<f32>>,
}

#[derive(Debug, thiserror::Error)]
pub enum VoiceError {
    #[error("embedding harus berdimensi {EMBEDDING_DIM}, diterima {0}")]
    WrongDimension(usize),
    #[error("minimal satu embedding wajib disertakan")]
    Empty,
    #[error("nama tidak boleh kosong")]
    EmptyName,
}

#[derive(Debug, Clone, Serialize)]
pub struct MatchResult {
    pub user_id: String,
    pub name: String,
    pub score: f32,
}

#[derive(Default)]
pub struct VoiceStore {
    profiles: Arc<RwLock<HashMap<String, VoiceProfile>>>,
    /// Kalau diisi, profil disimpan ke file ini setelah tiap perubahan dan
    /// dimuat ulang saat start -- supaya tidak hilang tiap container
    /// restart/rebuild. Path ini wajib menunjuk ke direktori yang di-mount
    /// dari host (lihat docker-compose.yml), karena filesystem container
    /// sendiri ikut dibuang saat container dibuat ulang.
    persist_path: Option<PathBuf>,
}

impl VoiceStore {
    /// `persist_path: None` = murni in-memory (dipakai di test, atau kalau
    /// memang tidak perlu bertahan antar restart).
    pub fn new(persist_path: Option<PathBuf>) -> Self {
        let initial = persist_path
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| match serde_json::from_str::<HashMap<String, VoiceProfile>>(&s) {
                Ok(m) => Some(m),
                Err(e) => {
                    tracing::warn!(error = %e, "file profil suara ada tapi gagal diurai, mulai kosong");
                    None
                }
            })
            .unwrap_or_default();

        if !initial.is_empty() {
            tracing::info!(profiles = initial.len(), "profil suara dimuat dari disk");
        }

        Self {
            profiles: Arc::new(RwLock::new(initial)),
            persist_path,
        }
    }

    /// Tulis seluruh isi store ke disk. Best-effort: gagal menulis hanya
    /// dicatat sebagai warning, tidak menggagalkan request pengguna --
    /// fitur ini kenyamanan tambahan, bukan jalur kritis.
    async fn persist(&self, map: &HashMap<String, VoiceProfile>) {
        let Some(path) = &self.persist_path else { return };
        let json = match serde_json::to_string(map) {
            Ok(j) => j,
            Err(e) => {
                tracing::warn!(error = %e, "gagal menyerialisasi profil suara");
                return;
            }
        };
        if let Some(parent) = path.parent() {
            if let Err(e) = tokio::fs::create_dir_all(parent).await {
                tracing::warn!(error = %e, path = %parent.display(), "gagal membuat direktori data");
                return;
            }
        }
        // Tulis ke file sementara lalu rename, supaya proses yang terhenti
        // di tengah jalan tidak meninggalkan file JSON setengah jadi.
        let tmp = path.with_extension("json.tmp");
        if let Err(e) = tokio::fs::write(&tmp, &json).await {
            tracing::warn!(error = %e, "gagal menulis file sementara profil suara");
            return;
        }
        if let Err(e) = tokio::fs::rename(&tmp, path).await {
            tracing::warn!(error = %e, "gagal mengganti nama file profil suara");
        }
    }

    pub async fn enroll(
        &self,
        user_id: String,
        name: String,
        embeddings: Vec<Vec<f32>>,
    ) -> Result<(), VoiceError> {
        if name.trim().is_empty() {
            return Err(VoiceError::EmptyName);
        }
        if embeddings.is_empty() {
            return Err(VoiceError::Empty);
        }
        for e in &embeddings {
            if e.len() != EMBEDDING_DIM {
                return Err(VoiceError::WrongDimension(e.len()));
            }
        }

        let mut map = self.profiles.write().await;
        map.insert(user_id.clone(), VoiceProfile { user_id, name, embeddings });
        self.persist(&map).await;
        Ok(())
    }

    pub async fn list(&self) -> Vec<VoiceProfile> {
        self.profiles.read().await.values().cloned().collect()
    }

    pub async fn delete(&self, user_id: &str) -> bool {
        let mut map = self.profiles.write().await;
        let existed = map.remove(user_id).is_some();
        if existed {
            self.persist(&map).await;
        }
        existed
    }

    pub async fn best_match(&self, query: &[f32]) -> Option<MatchResult> {
        if query.len() != EMBEDDING_DIM {
            return None;
        }
        let map = self.profiles.read().await;
        let mut best: Option<MatchResult> = None;

        for profile in map.values() {
            for emb in &profile.embeddings {
                let score = cosine_similarity(query, emb);
                let better = match &best {
                    Some(b) => score > b.score,
                    None => true,
                };
                if better {
                    best = Some(MatchResult {
                        user_id: profile.user_id.clone(),
                        name: profile.name.clone(),
                        score,
                    });
                }
            }
        }
        best
    }
}

fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let dot: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    let norm_a: f32 = a.iter().map(|x| x * x).sum::<f32>().sqrt();
    let norm_b: f32 = b.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm_a == 0.0 || norm_b == 0.0 {
        return 0.0;
    }
    dot / (norm_a * norm_b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vec_of(val: f32) -> Vec<f32> {
        let mut v = vec![0.0; EMBEDDING_DIM];
        v[0] = val;
        v[1] = 1.0 - val;
        v
    }

    #[tokio::test]
    async fn menolak_dimensi_salah() {
        let store = VoiceStore::new(None);
        let err = store
            .enroll("u1".into(), "Revan".into(), vec![vec![0.1, 0.2]])
            .await
            .unwrap_err();
        assert!(matches!(err, VoiceError::WrongDimension(2)));
    }

    #[tokio::test]
    async fn cocok_dengan_skor_tinggi_untuk_vektor_identik() {
        let store = VoiceStore::new(None);
        let v = vec_of(0.8);
        store.enroll("u1".into(), "Revan".into(), vec![v.clone()]).await.unwrap();

        let m = store.best_match(&v).await.unwrap();
        assert_eq!(m.user_id, "u1");
        assert!(m.score > 0.99);
    }

    #[tokio::test]
    async fn tidak_cocok_mengembalikan_none_bila_tidak_ada_profil() {
        let store = VoiceStore::new(None);
        assert!(store.best_match(&vec_of(0.5)).await.is_none());
    }

    #[tokio::test]
    async fn mengambil_skor_terbaik_di_antara_banyak_sampel() {
        let store = VoiceStore::new(None);
        store
            .enroll(
                "u1".into(),
                "Revan".into(),
                vec![vec_of(0.1), vec_of(0.9)],
            )
            .await
            .unwrap();

        let m = store.best_match(&vec_of(0.9)).await.unwrap();
        assert!(m.score > 0.99);
    }

    #[tokio::test]
    async fn bertahan_setelah_dimuat_ulang_dari_file() {
        let path = std::env::temp_dir()
            .join(format!("cms-ai-voice-test-{}.json", uuid::Uuid::new_v4()));

        let store = VoiceStore::new(Some(path.clone()));
        store.enroll("u1".into(), "Revan".into(), vec![vec_of(0.7)]).await.unwrap();

        // Simulasikan restart: instance baru, path yang sama.
        let reloaded = VoiceStore::new(Some(path.clone()));
        let profiles = reloaded.list().await;
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].name, "Revan");

        let _ = std::fs::remove_file(&path);
    }
}
