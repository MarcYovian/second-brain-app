use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("api_tokens", |table| {
            table.id();
            table.foreign_id("user_id").references("users").cascade_on_delete();
            table.index(["user_id"]);
            table.text("name");
            table.text("token_hash").unique();
            table.jsonb("abilities").default("[]");
            table.timestamp("last_used_at").nullable();
            table.timestamp("expires_at").nullable();
            table.timestamps();
        })
        .await
}
