use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("oauth_auth_codes", |table| {
            table.id();
            table
                .foreign_id("oauth_client_id")
                .references("oauth_clients")
                .cascade_on_delete();
            table.index(["oauth_client_id"]);
            table.foreign_id("user_id").references("users").cascade_on_delete();
            table.text("code_hash").unique();
            table.text("redirect_uri");
            table.text("scope");
            table.text("resource").nullable();
            table.text("code_challenge");
            table.text("code_challenge_method");
            table.timestamp("expires_at");
            table.timestamp("used_at").nullable();
            table.timestamps();
        })
        .await
}
