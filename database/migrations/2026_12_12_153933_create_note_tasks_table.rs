use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("note_tasks", |table| {
            table.id();
            table.foreign_id("note_id").references("notes").cascade_on_delete();
            table.integer("line");
            table.text("text");
            table.string("status").index();
            table.string("priority").index();
            table.date("due_on").nullable();
            table.timestamps();
        })
        .await
}
