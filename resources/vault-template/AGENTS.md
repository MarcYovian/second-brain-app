# Agent Operating Rules ({{name}})

- **Vault**: `{{name}}` (`{{slug}}`, kind: `{{kind}}`)
- **Created**: {{created_on}}

## Boundaries

1. Operate strictly inside this vault. Use relative paths from the vault root.
2. Keep raw captures in `00_raw/inbox/` and `00_raw/web/` until synthesized into `02_wiki/`.
3. Maintain valid YAML frontmatter (`title`, `tags`) on structured notes in `01_projects/` and `02_wiki/`.
4. Prefer wikilinks (`[[note-name]]`) to connect related concepts and keep `INDEX.md` files up to date.
5. Never commit secrets, credentials, `.env*` files, or binary database artifacts.
