use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("notes", |table| {
            table.id();
            table.string("path").unique();
            table.string("title");
            table.string("folder").index();
            table.jsonb("frontmatter");
            table.json("tags");
            table.string("content_hash");
            table.timestamp("modified_at");
            table.timestamp("indexed_at");
            table.timestamps();
        })
        .await
}
