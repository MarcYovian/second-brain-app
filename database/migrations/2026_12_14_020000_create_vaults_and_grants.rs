use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("vaults", |table| {
            table.id();
            table.foreign_id("user_id").references("users").cascade_on_delete();
            table.string("slug").unique();
            table.string("name");
            table.string("root_path").unique();
            table.string("kind").default("personal");
            table.boolean("is_default").default(false);
            table.boolean("notify_telegram").default(false);
            table.jsonb("settings").default("{}");
            table.timestamp("archived_at").nullable();
            table.timestamps();
        })
        .await?;

    tx.query("CREATE UNIQUE INDEX vaults_one_default ON vaults (user_id) WHERE is_default")
        .statement()
        .await?;

    tx.schema()
        .create("api_token_vaults", |table| {
            table.id();
            table
                .foreign_id("api_token_id")
                .references("api_tokens")
                .cascade_on_delete();
            table.foreign_id("vault_id").references("vaults").cascade_on_delete();
            table.jsonb("abilities").nullable();
            table.timestamps();
            table.unique(["api_token_id", "vault_id"]);
            table.index(["vault_id"]);
        })
        .await?;

    tx.schema()
        .create("mcp_audit_logs", |table| {
            table.id();
            table.foreign_id("vault_id").references("vaults").cascade_on_delete();
            table
                .foreign_id("api_token_id")
                .nullable()
                .references("api_tokens")
                .null_on_delete();
            table.text("tool");
            table.text("path_hash").nullable();
            table.boolean("ok");
            table.text("error_code").nullable();
            table.timestamps();
            table.index(["vault_id", "created_at"]);
        })
        .await?;

    for table_name in [
        "notes",
        "note_chunks",
        "note_links",
        "note_tasks",
        "inbox_items",
        "automation_runs",
        "oauth_auth_codes",
        "oauth_refresh_tokens",
    ] {
        tx.schema()
            .alter(table_name, |table| {
                table
                    .foreign_id("vault_id")
                    .nullable()
                    .references("vaults")
                    .cascade_on_delete();
            })
            .await?;
    }

    Ok(())
}
