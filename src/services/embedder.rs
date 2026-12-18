use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use fastembed::{EmbeddingModel, TextEmbedding, TextInitOptions};
use laravel::db::Vector;
use laravel::http::client;
use laravel::task;
use laravel::time::ToSpan;
use serde::Deserialize;
use serde_json::json;

use crate::config::{EmbedderConfig, EmbedderSettings};

pub const EMBEDDING_DIMENSIONS: usize = 384;

type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Clone)]
pub struct Embedder {
    settings: EmbedderSettings,
    local: Arc<dyn LocalEmbedder>,
}

impl Embedder {
    #[must_use]
    pub fn from_env() -> Self {
        Self::from_settings(EmbedderSettings::from_env())
    }

    #[must_use]
    pub fn from_config(config: &EmbedderConfig) -> Self {
        Self::from_settings(config.settings())
    }

    #[must_use]
    pub fn from_settings(settings: EmbedderSettings) -> Self {
        let backend = FastEmbedBackend {
            cache_dir: settings.cache_dir.clone(),
            intra_threads: settings.intra_threads,
            inter_threads: settings.inter_threads,
        };
        Self::with_local_backend(settings, backend)
    }

    #[must_use]
    pub fn fake() -> Self {
        Self::fake_with_settings(EmbedderSettings::default())
    }

    #[must_use]
    pub fn fake_with_settings(settings: EmbedderSettings) -> Self {
        Self::with_local_backend(settings, FakeBackend)
    }

    fn with_local_backend<B: LocalModelBackend>(settings: EmbedderSettings, backend: B) -> Self {
        let local = Arc::new(LocalEngine::new(backend, settings.batch_size, settings.idle_ttl));
        Self { settings, local }
    }

    #[must_use]
    pub fn settings(&self) -> &EmbedderSettings {
        &self.settings
    }

    #[must_use]
    pub fn is_loaded(&self) -> bool {
        self.local.is_loaded()
    }

    pub async fn embed_texts(&self, texts: Vec<String>) -> laravel::Result<Vec<Vector>> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }

        if let Some(remote_url) = self.settings.remote_url.as_deref() {
            return self.embed_remote(remote_url, texts).await;
        }

        let raw = self.embed_local_raw(texts).await?;
        Ok(raw.into_iter().map(Vector::from).collect())
    }

    pub async fn embed_local_raw(&self, texts: Vec<String>) -> laravel::Result<Vec<Vec<f32>>> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }

        self.local.embed_local_raw(texts).await
    }

    async fn embed_remote(&self, url: &str, texts: Vec<String>) -> laravel::Result<Vec<Vector>> {
        #[derive(Deserialize)]
        struct RemoteEmbeddingsResponse {
            embeddings: Vec<Vec<f32>>,
        }

        let timeout_secs = i64::try_from(self.settings.http_timeout.as_secs().max(1)).unwrap_or(i64::MAX);
        let timeout = timeout_secs.seconds();
        let mut all_vectors = Vec::with_capacity(texts.len());

        for chunk in texts.chunks(self.settings.batch_size) {
            let mut request = client::post(url)
                .header("x-embedder-token", &self.settings.internal_token)
                .timeout(timeout)
                .json(json!({ "texts": chunk }))
                .ensure_successful();
            if let Some(app_host) = self.settings.app_host.as_deref() {
                request = request.header("host", app_host);
            }
            let response = request.await?;

            let decoded: RemoteEmbeddingsResponse = response.json()?;
            validate_batch_vectors(&decoded.embeddings, chunk.len())?;

            all_vectors.extend(decoded.embeddings.into_iter().map(Vector::from));
        }

        Ok(all_vectors)
    }
}

trait LocalEmbedder: Send + Sync + 'static {
    fn embed_local_raw(&self, texts: Vec<String>) -> BoxFuture<'_, laravel::Result<Vec<Vec<f32>>>>;
    fn is_loaded(&self) -> bool;
}

trait LocalModelBackend: Send + Sync + 'static {
    type Model: Send + 'static;

    fn load(&self) -> laravel::Result<Self::Model>;
    fn embed(&self, model: &mut Self::Model, texts: &[String], batch_size: usize) -> laravel::Result<Vec<Vec<f32>>>;
}

struct ModelSlot<M> {
    model: Option<M>,
    last_used: Option<Instant>,
    generation: u64,
}

impl<M> Default for ModelSlot<M> {
    fn default() -> Self {
        Self {
            model: None,
            last_used: None,
            generation: 0,
        }
    }
}

struct LocalEngine<B: LocalModelBackend> {
    backend: Arc<B>,
    slot: Arc<Mutex<ModelSlot<B::Model>>>,
    batch_size: usize,
    idle_ttl: Option<Duration>,
}

impl<B: LocalModelBackend> LocalEngine<B> {
    fn new(backend: B, batch_size: usize, idle_ttl: Option<Duration>) -> Self {
        Self {
            backend: Arc::new(backend),
            slot: Arc::new(Mutex::new(ModelSlot::default())),
            batch_size: batch_size.max(1),
            idle_ttl,
        }
    }

    fn schedule_idle_unload(&self, expected_gen: u64, ttl: Duration) {
        let slot = Arc::clone(&self.slot);
        laravel::task::spawn(async move {
            let mut wait = ttl;
            loop {
                laravel::task::sleep(wait).await;
                let slot_for_blocking = Arc::clone(&slot);
                let next_wait = task::spawn_blocking(move || {
                    let dropped;
                    let remaining = {
                        let Ok(mut guard) = slot_for_blocking.lock() else {
                            return None;
                        };
                        if guard.generation != expected_gen {
                            return None;
                        }
                        let last_used = guard.last_used?;
                        let elapsed = last_used.elapsed();
                        if elapsed < ttl {
                            dropped = None;
                            Some(ttl.saturating_sub(elapsed))
                        } else {
                            dropped = guard.model.take();
                            None
                        }
                    };
                    drop(dropped);
                    remaining
                })
                .await
                .ok()
                .flatten();

                match next_wait {
                    Some(remaining) => wait = remaining,
                    None => break,
                }
            }
        });
    }
}

impl<B: LocalModelBackend> LocalEmbedder for LocalEngine<B> {
    fn embed_local_raw(&self, texts: Vec<String>) -> BoxFuture<'_, laravel::Result<Vec<Vec<f32>>>> {
        type BlockingOutcome = (laravel::Result<Vec<Vec<f32>>>, Option<u64>);

        Box::pin(async move {
            let backend = Arc::clone(&self.backend);
            let slot = Arc::clone(&self.slot);
            let batch_size = self.batch_size;

            let (result, completed_gen) = task::spawn_blocking(move || -> laravel::Result<BlockingOutcome> {
                let mut guard = slot
                    .lock()
                    .map_err(|_| laravel::Error::msg("embedder mutex poisoned"))?;

                if guard.model.is_none() {
                    let loaded = backend.load()?;
                    guard.model = Some(loaded);
                }

                let model = guard
                    .model
                    .as_mut()
                    .ok_or_else(|| laravel::Error::msg("embedder failed to initialize"))?;

                let mut all_embeddings = Vec::with_capacity(texts.len());
                let mut run_error = None;
                for chunk in texts.chunks(batch_size) {
                    match backend.embed(model, chunk, batch_size) {
                        Ok(vectors) => {
                            if let Err(err) = validate_batch_vectors(&vectors, chunk.len()) {
                                run_error = Some(err);
                                break;
                            }
                            all_embeddings.extend(vectors);
                        }
                        Err(err) => {
                            run_error = Some(err);
                            break;
                        }
                    }
                }

                guard.last_used = Some(Instant::now());
                guard.generation = guard.generation.wrapping_add(1);
                let generation = guard.generation;
                drop(guard);

                match run_error {
                    Some(err) => Ok((Err(err), Some(generation))),
                    None => Ok((Ok(all_embeddings), Some(generation))),
                }
            })
            .await??;

            if let (Some(ttl), Some(expected_gen)) = (self.idle_ttl, completed_gen) {
                self.schedule_idle_unload(expected_gen, ttl);
            }

            result
        })
    }

    fn is_loaded(&self) -> bool {
        self.slot.lock().map(|guard| guard.model.is_some()).unwrap_or(false)
    }
}

struct FastEmbedBackend {
    cache_dir: PathBuf,
    intra_threads: Option<usize>,
    inter_threads: Option<usize>,
}

impl LocalModelBackend for FastEmbedBackend {
    type Model = TextEmbedding;

    fn load(&self) -> laravel::Result<Self::Model> {
        std::fs::create_dir_all(&self.cache_dir)?;
        let mut options = TextInitOptions::new(EmbeddingModel::ParaphraseMLMiniLML12V2)
            .with_cache_dir(self.cache_dir.clone())
            .with_show_download_progress(false)
            .with_session_config("session.intra_op.allow_spinning", "0")
            .with_session_config("session.inter_op.allow_spinning", "0");

        if let Some(intra_threads) = self.intra_threads {
            options = options.with_intra_threads(intra_threads);
        }

        tracing::debug!(
            cache_dir = %self.cache_dir.display(),
            intra_threads = ?self.intra_threads,
            inter_threads = ?self.inter_threads,
            "loading fastembed ONNX model"
        );

        Ok(TextEmbedding::try_new(options)?)
    }

    fn embed(&self, model: &mut Self::Model, texts: &[String], batch_size: usize) -> laravel::Result<Vec<Vec<f32>>> {
        Ok(model.embed(texts, Some(batch_size))?)
    }
}

struct FakeBackend;

impl LocalModelBackend for FakeBackend {
    type Model = ();

    fn load(&self) -> laravel::Result<Self::Model> {
        Ok(())
    }

    fn embed(&self, _model: &mut Self::Model, texts: &[String], _batch_size: usize) -> laravel::Result<Vec<Vec<f32>>> {
        Ok(texts.iter().map(|text| fake_embed_one_raw(text)).collect())
    }
}

fn validate_batch_vectors(vectors: &[Vec<f32>], expected_count: usize) -> laravel::Result<()> {
    if vectors.len() != expected_count {
        return Err(laravel::Error::msg(format!(
            "embedder returned {} embeddings for {expected_count} inputs",
            vectors.len()
        )));
    }

    for (index, vector) in vectors.iter().enumerate() {
        if vector.len() != EMBEDDING_DIMENSIONS {
            return Err(laravel::Error::msg(format!(
                "embedder vector at index {index} has {} dimensions, expected {EMBEDDING_DIMENSIONS}",
                vector.len()
            )));
        }
    }

    Ok(())
}

pub fn fake_embed_texts(texts: Vec<String>) -> Vec<Vector> {
    texts.into_iter().map(|text| fake_embed_one(&text)).collect()
}

fn fake_embed_one(text: &str) -> Vector {
    Vector::from(fake_embed_one_raw(text))
}

fn fake_embed_one_raw(text: &str) -> Vec<f32> {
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

    values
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

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use laravel::http::{Method, client};

    use super::*;

    use crate::config::parse_app_host;

    fn embedder_test_app() -> laravel::Application {
        crate::configure()
            .for_testing(env!("CARGO_MANIFEST_DIR"))
            .with_envs([
                ("APP_ENV", "testing"),
                ("APP_DEBUG", "true"),
                ("BROADCAST_CONNECTION", "discard"),
                ("CACHE_STORE", "memory"),
                ("FEATURE_STORE", "memory"),
                ("INERTIA_SSR", "false"),
                ("MAIL_MAILER", "log"),
                ("OTEL_SDK_DISABLED", "true"),
                ("QUEUE_CONNECTION", "sync"),
                ("SEARCH_ENGINE", "discard"),
                ("SESSION_DRIVER", "memory"),
                ("SMS_SENDER", "log"),
                ("WORKFLOW_STORE", "memory"),
            ])
            .create()
    }

    struct InstrumentedModel {
        drops: Arc<AtomicUsize>,
    }

    impl Drop for InstrumentedModel {
        fn drop(&mut self) {
            self.drops.fetch_add(1, Ordering::SeqCst);
        }
    }

    type RecordedBatches = Arc<Mutex<Vec<(Vec<String>, usize)>>>;

    #[derive(Clone)]
    struct RecordingBackend {
        loads: Arc<AtomicUsize>,
        drops: Arc<AtomicUsize>,
        recorded_batches: RecordedBatches,
        embed_delay: Duration,
    }

    impl RecordingBackend {
        fn new() -> Self {
            Self {
                loads: Arc::new(AtomicUsize::new(0)),
                drops: Arc::new(AtomicUsize::new(0)),
                recorded_batches: Arc::new(Mutex::new(Vec::new())),
                embed_delay: Duration::ZERO,
            }
        }

        fn with_delay(mut self, delay: Duration) -> Self {
            self.embed_delay = delay;
            self
        }
    }

    impl LocalModelBackend for RecordingBackend {
        type Model = InstrumentedModel;

        fn load(&self) -> laravel::Result<Self::Model> {
            self.loads.fetch_add(1, Ordering::SeqCst);
            Ok(InstrumentedModel {
                drops: Arc::clone(&self.drops),
            })
        }

        fn embed(
            &self,
            _model: &mut Self::Model,
            texts: &[String],
            batch_size: usize,
        ) -> laravel::Result<Vec<Vec<f32>>> {
            if !self.embed_delay.is_zero() {
                std::thread::sleep(self.embed_delay);
            }
            self.recorded_batches
                .lock()
                .expect("recorded_batches lock")
                .push((texts.to_vec(), batch_size));
            Ok(texts.iter().map(|text| fake_embed_one_raw(text)).collect())
        }
    }

    #[laravel::test(app = embedder_test_app)]
    async fn local_fallback_runs_when_remote_url_is_empty() -> laravel::Result<()> {
        let http = client::fake().prevent_stray_requests();
        let backend = RecordingBackend::new();
        let settings = EmbedderSettings::from_parts(
            "   ",
            "token".to_string(),
            2,
            1,
            4,
            0,
            30,
            PathBuf::from("storage/app/fastembed"),
            "https://brain.example.com/path",
        );
        assert!(settings.remote_url.is_none());
        assert_eq!(settings.intra_threads, Some(2));
        assert_eq!(settings.inter_threads, Some(1));
        assert_eq!(settings.batch_size, 4);
        assert_eq!(settings.app_host.as_deref(), Some("brain.example.com"));

        let embedder = Embedder::with_local_backend(settings, backend.clone());
        assert!(!embedder.is_loaded());

        let vectors = embedder
            .embed_texts(vec!["alpha".to_string(), "beta".to_string()])
            .await?;

        assert_eq!(vectors.len(), 2);
        assert_eq!(vectors[0].len(), EMBEDDING_DIMENSIONS);
        assert_eq!(vectors, fake_embed_texts(vec!["alpha".to_string(), "beta".to_string()]));
        assert!(embedder.is_loaded());
        assert_eq!(backend.loads.load(Ordering::SeqCst), 1);
        http.assert_nothing_sent();

        // Empty input returns empty vector without loading model.
        let empty_embedder = Embedder::with_local_backend(EmbedderSettings::default(), RecordingBackend::new());
        assert!(empty_embedder.embed_texts(Vec::new()).await?.is_empty());
        assert!(!empty_embedder.is_loaded());

        Ok(())
    }

    #[laravel::test(app = embedder_test_app)]
    async fn batch_splitting_preserves_order_and_clamps_per_call_size() -> laravel::Result<()> {
        let backend = RecordingBackend::new();
        let settings = EmbedderSettings {
            batch_size: 2,
            ..EmbedderSettings::default()
        };
        let embedder = Embedder::with_local_backend(settings, backend.clone());

        let inputs: Vec<String> = (0..5).map(|i| format!("chunk-{i} content")).collect();
        let vectors = embedder.embed_texts(inputs.clone()).await?;

        assert_eq!(vectors, fake_embed_texts(inputs.clone()));

        let batches = backend.recorded_batches.lock().expect("recorded_batches lock").clone();
        assert_eq!(batches.len(), 3);
        assert_eq!(batches[0], (inputs[0..2].to_vec(), 2));
        assert_eq!(batches[1], (inputs[2..4].to_vec(), 2));
        assert_eq!(batches[2], (inputs[4..5].to_vec(), 2));

        // Verify batch_size clamping to 1..=256 and parse_app_host edge cases.
        let low = EmbedderSettings::from_parts("", String::new(), 0, 0, 0, 0, 120, PathBuf::new(), "");
        let high = EmbedderSettings::from_parts("", String::new(), 0, 0, 999, 0, 120, PathBuf::new(), "");
        assert_eq!(low.batch_size, 1);
        assert_eq!(high.batch_size, 256);
        assert_eq!(
            parse_app_host("https://brain.example.com/notes?q=1"),
            Some("brain.example.com".to_string())
        );
        assert_eq!(
            parse_app_host("https://brain.example.com:8443/api"),
            Some("brain.example.com".to_string())
        );
        assert_eq!(parse_app_host("http://[::1]:8000"), Some("[::1]".to_string()));
        assert_eq!(parse_app_host("   "), None);

        Ok(())
    }

    #[laravel::test(app = embedder_test_app)]
    async fn idle_unload_drops_model_after_ttl_and_reloads_cleanly() -> laravel::Result<()> {
        let backend = RecordingBackend::new();
        let settings = EmbedderSettings {
            idle_ttl: Some(Duration::from_millis(60)),
            ..EmbedderSettings::default()
        };
        let embedder = Embedder::with_local_backend(settings, backend.clone());

        assert!(!embedder.is_loaded());
        let first = embedder.embed_local_raw(vec!["first".to_string()]).await?;
        assert_eq!(first.len(), 1);
        assert!(embedder.is_loaded());
        assert_eq!(backend.loads.load(Ordering::SeqCst), 1);

        // Wait past TTL for the background unload task to complete.
        for _ in 0..30 {
            if !embedder.is_loaded() {
                break;
            }
            task::sleep(Duration::from_millis(20)).await;
        }
        assert!(!embedder.is_loaded());
        assert_eq!(backend.drops.load(Ordering::SeqCst), 1);

        // Next request reloads cleanly.
        let second = embedder.embed_local_raw(vec!["second".to_string()]).await?;
        assert_eq!(second.len(), 1);
        assert!(embedder.is_loaded());
        assert_eq!(backend.loads.load(Ordering::SeqCst), 2);

        Ok(())
    }

    #[laravel::test(app = embedder_test_app)]
    async fn idle_unload_does_not_fire_prematurely_when_activity_refreshes_last_used() -> laravel::Result<()> {
        let backend = RecordingBackend::new().with_delay(Duration::from_millis(15));
        let settings = EmbedderSettings {
            idle_ttl: Some(Duration::from_millis(120)),
            ..EmbedderSettings::default()
        };
        let embedder = Embedder::with_local_backend(settings, backend.clone());

        embedder.embed_local_raw(vec!["t0".to_string()]).await?;
        assert!(embedder.is_loaded());

        // Refresh activity at ~70ms (before the 120ms TTL expires).
        task::sleep(Duration::from_millis(70)).await;
        embedder.embed_local_raw(vec!["t1".to_string()]).await?;

        // At ~140ms from t0 (past initial 120ms deadline, only ~70ms since t1),
        // the old timer must have cancelled and the model must remain loaded.
        task::sleep(Duration::from_millis(65)).await;
        assert!(embedder.is_loaded());
        assert_eq!(backend.loads.load(Ordering::SeqCst), 1);
        assert_eq!(backend.drops.load(Ordering::SeqCst), 0);

        // Concurrent requests also do not cause double-load or premature drop.
        let (r1, r2) = task::try_join!(
            embedder.embed_local_raw(vec!["c1".to_string()]),
            embedder.embed_local_raw(vec!["c2".to_string()]),
        )?;
        assert_eq!(r1.len(), 1);
        assert_eq!(r2.len(), 1);
        assert!(embedder.is_loaded());
        assert_eq!(backend.loads.load(Ordering::SeqCst), 1);

        // After going genuinely idle past TTL from the last request, it unloads once.
        for _ in 0..30 {
            if !embedder.is_loaded() {
                break;
            }
            task::sleep(Duration::from_millis(25)).await;
        }
        assert!(!embedder.is_loaded());
        assert_eq!(backend.drops.load(Ordering::SeqCst), 1);

        Ok(())
    }

    #[laravel::test(app = embedder_test_app)]
    async fn remote_http_delegates_batches_with_token_and_validates_responses() -> laravel::Result<()> {
        let http = client::fake()
            .with(
                "http://app.internal/api/internal/embeddings",
                |req: &client::Request| {
                    let texts = req.data()["texts"]
                        .as_array()
                        .expect("texts array")
                        .iter()
                        .map(|v| v.as_str().expect("string item").to_string())
                        .collect::<Vec<_>>();
                    let embeddings: Vec<Vec<f32>> = texts.iter().map(|t| fake_embed_one_raw(t)).collect();
                    json!({ "embeddings": embeddings })
                },
            )
            .prevent_stray_requests();

        let backend = RecordingBackend::new();
        let settings = EmbedderSettings {
            remote_url: Some("http://app.internal/api/internal/embeddings".to_string()),
            internal_token: "super-secret-internal-token".to_string(),
            batch_size: 2,
            http_timeout: Duration::from_secs(30),
            app_host: Some("brain.example.com".to_string()),
            ..EmbedderSettings::default()
        };
        let embedder = Embedder::with_local_backend(settings.clone(), backend.clone());

        let inputs: Vec<String> = vec!["one", "two", "three", "four", "five"]
            .into_iter()
            .map(str::to_string)
            .collect();
        let vectors = embedder.embed_texts(inputs.clone()).await?;
        assert_eq!(vectors, fake_embed_texts(inputs));
        assert_eq!(backend.loads.load(Ordering::SeqCst), 0);
        assert!(!embedder.is_loaded());

        http.assert_sent_count(3);
        http.assert_sent(|req| {
            req.method() == Method::POST
                && req.url() == "http://app.internal/api/internal/embeddings"
                && req.has_header("x-embedder-token", "super-secret-internal-token")
                && req.has_header("host", "brain.example.com")
                && req.data()["texts"].as_array().is_some_and(|arr| arr.len() == 2)
        });
        http.assert_sent(|req| {
            req.has_header("x-embedder-token", "super-secret-internal-token")
                && req.has_header("host", "brain.example.com")
                && req.data()["texts"].as_array().is_some_and(|arr| arr.len() == 1)
        });

        // embed_local_raw must still execute locally even when remote_url is set.
        let local_raw = embedder.embed_local_raw(vec!["local-only".to_string()]).await?;
        assert_eq!(local_raw.len(), 1);
        assert_eq!(backend.loads.load(Ordering::SeqCst), 1);

        drop(http);

        // Length mismatch from remote server returns an error.
        let _http_len_mismatch = client::fake()
            .with(
                "http://app.internal/api/internal/embeddings",
                json!({ "embeddings": [] }),
            )
            .prevent_stray_requests();
        let err = embedder
            .embed_texts(vec!["hello".to_string()])
            .await
            .expect_err("length mismatch must fail");
        assert!(err.to_string().contains("embeddings for 1 inputs"));

        drop(_http_len_mismatch);

        // Dimension mismatch from remote server returns an error.
        let _http_dim_mismatch = client::fake()
            .with(
                "http://app.internal/api/internal/embeddings",
                json!({ "embeddings": [[0.1, 0.2, 0.3]] }),
            )
            .prevent_stray_requests();
        let err = embedder
            .embed_texts(vec!["hello".to_string()])
            .await
            .expect_err("dimension mismatch must fail");
        assert!(err.to_string().contains("expected 384"));

        drop(_http_dim_mismatch);

        // Non-2xx status from remote server propagates an error.
        let _http_500 = client::fake()
            .with(
                "http://app.internal/api/internal/embeddings",
                client::response().status(503).json(json!({ "message": "unavailable" })),
            )
            .prevent_stray_requests();
        assert!(
            embedder.embed_texts(vec!["hello".to_string()]).await.is_err(),
            "non-2xx status must propagate error"
        );

        Ok(())
    }
}
