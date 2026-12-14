use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("oauth_clients", |table| {
            table.id();
            table.foreign_id("user_id").references("users").cascade_on_delete();
            table.index(["user_id"]);
            table.text("name");
            table.text("client_id").unique();
            table.text("client_secret_hash").nullable();
            table.jsonb("redirect_uris").default("[]");
            table.boolean("is_dynamic").default(false);
            table.timestamp("last_used_at").nullable();
            table.timestamps();
        })
        .await
}
