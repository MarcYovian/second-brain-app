use std::collections::{BTreeSet, HashMap};

use laravel::config::Section;
use laravel::inertia::{self, Page, props};
use serde::Serialize;

use crate::config::VaultConfig;
use crate::http::handlers::tags_from_json;
use crate::models::{Note, NoteLink};
use crate::vault::{VaultContext, scope};

#[derive(Serialize)]
struct GraphNode {
    id: i64,
    path: String,
    title: String,
    folder: String,
    tags: Vec<String>,
    link_count: usize,
}

#[derive(Serialize)]
struct GraphEdge {
    id: i64,
    source: i64,
    target: i64,
    target_path: String,
}

pub async fn show(vault_config: Section<VaultConfig>) -> laravel::Result<Page> {
    let ctx = VaultContext::resolve_default_legacy(&vault_config).await?;
    show_for_vault(&ctx).await
}

pub(crate) async fn show_for_vault(ctx: &VaultContext) -> laravel::Result<Page> {
    let notes = scope::notes(ctx).order_by(Note::id.asc()).get().await?;
    let links = scope::links(ctx).order_by(NoteLink::id.asc()).get().await?;

    let mut edges = Vec::new();
    let mut broken_links_count = 0usize;
    let mut degree_map: HashMap<i64, usize> = HashMap::new();

    for link in links {
        if let Some(target_id) = link.target_note_id {
            *degree_map.entry(link.source_note_id).or_insert(0) += 1;
            *degree_map.entry(target_id).or_insert(0) += 1;
            edges.push(GraphEdge {
                id: link.id,
                source: link.source_note_id,
                target: target_id,
                target_path: link.target_path,
            });
        } else {
            broken_links_count += 1;
        }
    }

    let mut folder_set = BTreeSet::new();
    let mut nodes = Vec::with_capacity(notes.len());
    for note in notes {
        if !note.folder.is_empty() {
            folder_set.insert(note.folder.clone());
        }
        nodes.push(GraphNode {
            id: note.id,
            path: note.path,
            title: note.title,
            folder: note.folder,
            tags: tags_from_json(&note.tags),
            link_count: degree_map.get(&note.id).copied().unwrap_or(0),
        });
    }

    let folders: Vec<String> = folder_set.into_iter().collect();

    Ok(inertia::render(
        "Graph/Show",
        props! {
            nodes,
            edges,
            broken_links_count,
            folders,
        },
    ))
}
