use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("inbox_items", |table| {
            table.id();
            table.foreign_id("note_id").unique().references("notes").cascade_on_delete();
            table.text("status").default("pending").index();
            table.text("synthesized_into").nullable();
            table.timestamp("processed_at").nullable();
            table.timestamps();
        })
        .await
}
