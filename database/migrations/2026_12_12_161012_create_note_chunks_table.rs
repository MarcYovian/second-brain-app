use laravel::db::{Driver, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    if tx.driver() == Driver::Postgres {
        tx.schema().ensure_vector_extension().await?;
    }

    tx.schema()
        .create("note_chunks", |table| {
            table.id();
            table.foreign_id("note_id").references("notes").cascade_on_delete();
            table.integer("position");
            table.string("heading");
            table.string("breadcrumb");
            table.text("content");
            table.vector("embedding", 384).nullable().index();
            table.full_text(["content"]);
            table.timestamps();
        })
        .await
}
