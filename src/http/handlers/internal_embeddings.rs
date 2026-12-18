use laravel::http::StatusCode;
use laravel::prelude::*;
use serde_json::json;

use crate::services::Embedder;

#[laravel::input]
#[validate(anyone)]
pub struct StoreEmbeddingsInput {
    #[validate(max_items(256))]
    pub texts: Vec<String>,
}

pub async fn store(embedder: Inject<Embedder>, Valid(input): Valid<StoreEmbeddingsInput>) -> laravel::Result<Response> {
    if input.texts.is_empty() {
        return Ok((StatusCode::OK, Json(json!({ "embeddings": Vec::<Vec<f32>>::new() }))).into_response());
    }

    let vectors = embedder.embed_local_raw(input.texts).await?;
    Ok((StatusCode::OK, Json(json!({ "embeddings": vectors }))).into_response())
}
