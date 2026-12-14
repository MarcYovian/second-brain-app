use std::time::Instant;

use laravel::console::{Console, command};

use crate::config::VaultConfig;
use crate::vault::{SearchMode, VaultContext, hybrid_search};

/// Search indexed vault chunks using text, semantic, or hybrid mode.
#[command("vault:search")]
pub async fn vault_search(
    /// Search query string.
    query: String,
    /// Search mode: text, semantic, or hybrid.
    #[arg(long, default_value = "hybrid")]
    mode: String,
    /// Hybrid weight toward semantic similarity (0.0 = text, 1.0 = semantic).
    #[arg(long, default_value_t = 0.5)]
    alpha: f64,
    /// Maximum number of hits to return.
    #[arg(long, default_value_t = 5)]
    limit: usize,
    /// Minimum cosine similarity threshold for semantic/hybrid scoring.
    #[arg(long)]
    min_similarity: Option<f64>,
    console: &mut Console,
) -> laravel::Result<()> {
    let parsed_mode: SearchMode = mode.parse()?;
    let effective_alpha = match parsed_mode {
        SearchMode::Text => 0.0,
        SearchMode::Semantic => 1.0,
        SearchMode::Hybrid => alpha.clamp(0.0, 1.0),
    };

    let vault_config = laravel::config().section::<VaultConfig>().clone();
    let ctx = VaultContext::resolve_default_legacy(&vault_config).await?;
    let started = Instant::now();
    let hits = hybrid_search(&ctx, &query, limit, effective_alpha, min_similarity).await?;
    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;

    console.info(format!(
        "Found {} hit(s) in {:.1} ms (mode={}, alpha={:.2})",
        hits.len(),
        elapsed_ms,
        mode,
        effective_alpha
    ));

    for (idx, hit) in hits.iter().enumerate() {
        console.line(format!(
            "#{} [{}] {} ({}) -- {}",
            idx + 1,
            hit.path,
            hit.heading,
            hit.breadcrumb,
            hit.snippet
        ));
    }

    Ok(())
}
