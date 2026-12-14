use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("oauth_refresh_tokens", |table| {
            table.id();
            table
                .foreign_id("oauth_client_id")
                .references("oauth_clients")
                .cascade_on_delete();
            table.index(["oauth_client_id"]);
            table.foreign_id("user_id").references("users").cascade_on_delete();
            table
                .foreign_id("api_token_id")
                .references("api_tokens")
                .cascade_on_delete();
            table.index(["api_token_id"]);
            table.text("token_hash").unique();
            table.text("scope");
            table.text("resource").nullable();
            table.timestamp("expires_at");
            table.timestamp("revoked_at").nullable();
            table.timestamps();
        })
        .await
}
