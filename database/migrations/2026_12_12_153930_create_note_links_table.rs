use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("note_links", |table| {
            table.id();
            table.foreign_id("source_note_id").references("notes").cascade_on_delete();
            table.string("target_path").index();
            table.foreign_id("target_note_id").nullable().references("notes").null_on_delete();
            table.integer("line");
            table.text("context");
            table.timestamps();
        })
        .await
}
