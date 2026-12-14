use laravel::db::{self, Transaction};

pub async fn migrate(_tx: &mut Transaction<'_>) -> laravel::Result<()> {
    let Some(user_id) = db::query!("SELECT id FROM users ORDER BY id ASC LIMIT 1")
        .scalar::<i64>()
        .await?
    else {
        return Ok(());
    };

    db::query!(
        "INSERT INTO vaults (user_id, slug, name, root_path, kind, is_default, notify_telegram, settings, created_at, updated_at)
         VALUES ({user_id}, 'personal', 'Personal', 'personal', 'personal', TRUE, TRUE, '{{}}'::jsonb, NOW(), NOW())
         ON CONFLICT (slug) DO NOTHING"
    )
    .insert()
    .await?;

    let vault_id = db::query!("SELECT id FROM vaults WHERE slug = 'personal' LIMIT 1")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::Error::msg("default personal vault missing after insert"))?;

    db::query!("UPDATE notes SET vault_id = {vault_id} WHERE vault_id IS NULL")
        .update()
        .await?;
    db::query!("UPDATE note_chunks SET vault_id = {vault_id} WHERE vault_id IS NULL")
        .update()
        .await?;
    db::query!("UPDATE note_links SET vault_id = {vault_id} WHERE vault_id IS NULL")
        .update()
        .await?;
    db::query!("UPDATE note_tasks SET vault_id = {vault_id} WHERE vault_id IS NULL")
        .update()
        .await?;
    db::query!("UPDATE inbox_items SET vault_id = {vault_id} WHERE vault_id IS NULL")
        .update()
        .await?;
    db::query!("UPDATE automation_runs SET vault_id = {vault_id} WHERE vault_id IS NULL")
        .update()
        .await?;
    db::query!("UPDATE oauth_auth_codes SET vault_id = {vault_id} WHERE vault_id IS NULL")
        .update()
        .await?;
    db::query!("UPDATE oauth_refresh_tokens SET vault_id = {vault_id} WHERE vault_id IS NULL")
        .update()
        .await?;

    db::query!(
        "INSERT INTO api_token_vaults (api_token_id, vault_id, abilities, created_at, updated_at)
         SELECT id, {vault_id}, NULL, NOW(), NOW()
         FROM api_tokens
         ON CONFLICT (api_token_id, vault_id) DO NOTHING"
    )
    .insert()
    .await?;

    Ok(())
}
