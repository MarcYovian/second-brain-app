use std::time::Instant;

use laravel::console::{Console, command};

use crate::config::VaultConfig;
use crate::vault::{SearchMode, VaultContext, hybrid_search};

use super::resolve_target_vaults;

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
    /// Maximum number of hits to return per vault.
    #[arg(long, default_value_t = 5)]
    limit: usize,
    /// Minimum cosine similarity threshold for semantic/hybrid scoring.
    #[arg(long)]
    min_similarity: Option<f64>,
    /// Target a single active vault by slug (defaults to all active vaults).
    #[arg(long)]
    vault: Option<String>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let parsed_mode: SearchMode = mode.parse()?;
    let effective_alpha = match parsed_mode {
        SearchMode::Text => 0.0,
        SearchMode::Semantic => 1.0,
        SearchMode::Hybrid => alpha.clamp(0.0, 1.0),
    };

    let Some(targets) = resolve_target_vaults(vault.as_deref(), false, console).await? else {
        return Ok(1);
    };
    if targets.is_empty() {
        console.info("No active vaults configured.");
        return Ok(0);
    }

    let vault_config = laravel::config().section::<VaultConfig>().clone();
    let mut had_error = false;

    for record in targets {
        let slug = record.slug.clone();
        let ctx = match VaultContext::from_record(&record, vec!["*".to_string()], &vault_config) {
            Ok(ctx) => ctx,
            Err(err) => {
                console.error(format!("[{slug}] Failed to open vault: {err}"));
                had_error = true;
                continue;
            }
        };

        let started = Instant::now();
        match hybrid_search(&ctx, &query, limit, effective_alpha, min_similarity).await {
            Ok(hits) => {
                let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
                console.info(format!(
                    "[{slug}] Found {} hit(s) in {:.1} ms (mode={}, alpha={:.2})",
                    hits.len(),
                    elapsed_ms,
                    mode,
                    effective_alpha
                ));

                for (idx, hit) in hits.iter().enumerate() {
                    console.line(format!(
                        "[{slug}] #{} [{}] {} ({}) -- {}",
                        idx + 1,
                        hit.path,
                        hit.heading,
                        hit.breadcrumb,
                        hit.snippet
                    ));
                }
            }
            Err(err) => {
                console.error(format!("[{slug}] Search failed: {err}"));
                had_error = true;
            }
        }
    }

    if had_error { Ok(1) } else { Ok(0) }
}
