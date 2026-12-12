use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use fastembed::{EmbeddingModel, TextEmbedding, TextInitOptions};
use laravel::db::Vector;
use laravel::task;

const EMBEDDING_DIMENSIONS: usize = 384;
const DEFAULT_CACHE_DIR: &str = "storage/app/fastembed";

#[derive(Clone)]
pub struct Embedder {
    model: Arc<Mutex<Option<TextEmbedding>>>,
    cache_dir: PathBuf,
}

impl Embedder {
    pub fn from_env() -> Self {
        let cache_dir = std::env::var("FASTEMBED_CACHE_PATH")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .map_or_else(|| PathBuf::from(DEFAULT_CACHE_DIR), PathBuf::from);

        Self {
            model: Arc::new(Mutex::new(None)),
            cache_dir,
        }
    }

    pub async fn embed_texts(&self, texts: Vec<String>) -> laravel::Result<Vec<Vector>> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }

        let model_slot = Arc::clone(&self.model);
        let cache_dir = self.cache_dir.clone();

        task::spawn_blocking(move || {
            let mut guard = model_slot
                .lock()
                .map_err(|_| laravel::Error::msg("embedder mutex poisoned"))?;

            if guard.is_none() {
                std::fs::create_dir_all(&cache_dir)?;
                let options = TextInitOptions::new(EmbeddingModel::ParaphraseMLMiniLML12V2)
                    .with_cache_dir(cache_dir)
                    .with_show_download_progress(false);
                let model = TextEmbedding::try_new(options)?;
                *guard = Some(model);
            }

            let model = guard
                .as_mut()
                .ok_or_else(|| laravel::Error::msg("embedder failed to initialize"))?;
            let embeddings = model.embed(texts, None)?;
            Ok(embeddings.into_iter().map(Vector::from).collect())
        })
        .await?
    }
}

pub fn fake_embed_texts(texts: Vec<String>) -> Vec<Vector> {
    texts.into_iter().map(|text| fake_embed_one(&text)).collect()
}

fn fake_embed_one(text: &str) -> Vector {
    let mut values = vec![0.0_f32; EMBEDDING_DIMENSIONS];

    for token in text
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|part| !part.is_empty())
    {
        let normalized = token.to_lowercase();
        let hash = fnv1a_64(normalized.as_bytes());
        let index = (hash as usize) % EMBEDDING_DIMENSIONS;
        let sign = if (hash >> 63) == 0 { 1.0_f32 } else { -1.0_f32 };
        values[index] += sign;
    }

    let norm = values.iter().map(|value| value * value).sum::<f32>().sqrt();
    if norm > 0.0 {
        for value in &mut values {
            *value /= norm;
        }
    }

    Vector::from(values)
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0100_0000_01b3;

    let mut hash = OFFSET_BASIS;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(PRIME);
    }
    hash
}
