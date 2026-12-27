pub mod chunker;
pub mod context;
pub mod files;
pub mod frontmatter;
pub mod git;
pub mod host;
pub mod indexer;
pub mod links;
pub mod markdown;
pub mod patch;
pub mod path;
pub mod periodic;
pub mod provision;
pub mod scope;
pub mod search;
pub mod tasks;

pub use chunker::{ChunkContext, DEFAULT_MAX_CHUNK_CHARS, NoteChunkDraft, chunk_markdown, chunk_markdown_with_context};
pub use context::{MAX_INITIALIZE_INSTRUCTIONS_CHARS, VaultContext, build_initialize_instructions};
pub use files::{VaultEntry, content_hash};
pub use frontmatter::{
    ParsedNote, extract_tags, extract_title, frontmatter_to_json, parse_frontmatter, serialize_frontmatter,
};
pub use git::{GitIdentity, GitSyncResult, SyncLock, acquire_sync_lock, git_sync};
pub use host::{
    HostVaultMatch, extract_host_from_url, normalize_host, normalized_host_suffix, primary_app_host,
    resolve_host_vault, validate_custom_host, vault_subdomain_host, vault_subdomain_mcp_url, vault_trusted_hosts,
};
pub use indexer::{IndexOutcome, IndexSummary, index_full_vault, index_single_note, remove_note};
pub use links::{ExtractedLink, extract_links, resolve_link_target};
pub use markdown::{HeadingSection, extract_sections, find_block_ref_line};
pub use patch::{PatchMode, patch_markdown};
pub use path::{Vault, VaultError, VaultPath};
pub use periodic::{PeriodType, RecentChange, periodic_note_path, recent_changes};
pub use provision::{
    ALLOWED_KINDS, ProvisionVaultRequest, RESERVED_SLUGS, TEMPLATE_VERSION, derive_slug, provision_vault,
    render_template, validate_kind, validate_slug,
};
pub use search::{
    ComplexFilter, DEFAULT_MIN_SIMILARITY, HybridSearchOptions, SearchHit, SearchMode, complex_search, hybrid_search,
    hybrid_search_with_options, search_by_tag, simple_search,
};
pub use tasks::{ExtractedTask, extract_tasks, toggle_task_line};
