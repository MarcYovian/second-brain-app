use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE notes ALTER COLUMN vault_id SET NOT NULL",
        "ALTER TABLE note_chunks ALTER COLUMN vault_id SET NOT NULL",
        "ALTER TABLE note_links ALTER COLUMN vault_id SET NOT NULL",
        "ALTER TABLE note_tasks ALTER COLUMN vault_id SET NOT NULL",
        "ALTER TABLE inbox_items ALTER COLUMN vault_id SET NOT NULL",
        "ALTER TABLE oauth_auth_codes ALTER COLUMN vault_id SET NOT NULL",
        "ALTER TABLE oauth_refresh_tokens ALTER COLUMN vault_id SET NOT NULL",
    ] {
        tx.query(sql).statement().await?;
    }

    tx.schema()
        .alter("notes", |table| {
            table.drop_unique(["path"]);
            table.unique(["vault_id", "path"]);
            table.unique(["vault_id", "id"]);
        })
        .await?;

    tx.schema()
        .alter("note_chunks", |table| {
            table.drop_foreign(["note_id"]);
            table
                .foreign(["vault_id", "note_id"])
                .references("notes", ["vault_id", "id"])
                .cascade_on_delete();
            table.index(["vault_id"]);
        })
        .await?;

    tx.schema()
        .alter("note_links", |table| {
            table.drop_foreign(["source_note_id"]);
            table.drop_foreign(["target_note_id"]);
            table
                .foreign(["vault_id", "source_note_id"])
                .references("notes", ["vault_id", "id"])
                .cascade_on_delete();
            table.index(["vault_id"]);
        })
        .await?;

    // PostgreSQL 15+ column-level ON DELETE SET NULL preserves `vault_id NOT NULL`
    // while nulling only `target_note_id` when the referenced target note is deleted.
    tx.query(
        "ALTER TABLE note_links
         ADD CONSTRAINT note_links_vault_id_target_note_id_foreign
         FOREIGN KEY (vault_id, target_note_id)
         REFERENCES notes(vault_id, id)
         ON DELETE SET NULL (target_note_id)",
    )
    .statement()
    .await?;

    tx.schema()
        .alter("note_tasks", |table| {
            table.drop_foreign(["note_id"]);
            table
                .foreign(["vault_id", "note_id"])
                .references("notes", ["vault_id", "id"])
                .cascade_on_delete();
            table.index(["vault_id"]);
        })
        .await?;

    tx.schema()
        .alter("inbox_items", |table| {
            table.drop_foreign(["note_id"]);
            table
                .foreign(["vault_id", "note_id"])
                .references("notes", ["vault_id", "id"])
                .cascade_on_delete();
            table.index(["vault_id"]);
        })
        .await?;

    tx.schema()
        .alter("automation_runs", |table| {
            table.index(["vault_id", "name", "started_at"]);
        })
        .await?;

    tx.schema()
        .alter("oauth_auth_codes", |table| {
            table.index(["vault_id"]);
        })
        .await?;

    tx.schema()
        .alter("oauth_refresh_tokens", |table| {
            table.index(["vault_id"]);
        })
        .await?;

    Ok(())
}
