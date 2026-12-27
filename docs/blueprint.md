# Blueprint v2: Second Brain di Laravel Rust

Status: draft v2 (menggantikan v1). Proyek diperlakukan sebagai **proyek baru**: tidak ada port 1:1 dari kode Python/React lama, tidak ada kewajiban mengikuti struktur lama. Kode lama hanya dipakai sebagai referensi kebutuhan fitur.

Penanda: **[VERIFIED]** dicek langsung di dokumentasi `laravel-rust 0.3.0` (salinan di `second-brain-app/docs/laravel-rust-0.3.0/`) atau dijalankan. **[HYPOTHESIS]** wajib dibuktikan di spike Fase 0.

---

## 1. Keputusan yang dikunci

| # | Topik | Keputusan |
|---|---|---|
| D1 | Deploy | Docker Compose. Harvester aktivitas host tetap di host dan mengirim data lewat API |
| D2 | Vault | Folder markdown kompatibel Obsidian (wikilink, frontmatter). Tetap repo git terpisah (`second-brain`) |
| D3 | Scope MVP UI | Dashboard/Stats, Graph, Kanban, Notes, Integrations + command palette (Cmd+K) |
| D4 | Frontend | Inertia v3 + React 19 + TypeScript + Tailwind v4 (bawaan starter) |
| D5 | Strategi | Bangun baru, stack lama dipensiunkan setelah MVP jalan |
| D6 | Embedding | Model multilingual lokal, index dibangun ulang dari vault |
| D7 | Auth | Single user. Session untuk UI, bearer token (request guard) untuk API/MCP |
| D8 | MCP | 23 nama tool dan argumennya dipertahankan (lihat Q1, perlu konfirmasi ulang) |
| D9 | Database | **PostgreSQL 17 + pgvector**, container dan database sendiri, terpisah total dari `crypto-rust` |
| D10 | Standar kode | **Wajib** mengikuti struktur, konvensi, dan style resmi Laravel Rust (bagian 4) |
| D11 | Nama repo | `second-brain-app` (repo git terpisah dari vault) |
| D12 | Git vault | Commit + push otomatis **sekali sehari pukul 23:00 WIB**. Tidak ada commit per tulis |
| D13 | Reminder Telegram | Setiap hari pukul 08:00 WIB. Jadwal otomasi lain bebas |
| D14 | Mobile | UI responsif + PWA installable, tidak lebih |
| D15 | `00_inbox` | Symlink dihapus. Path kanonik `00_raw/inbox/`. File vault yang perlu dipindah dimigrasi sekali di Fase 6 |
| D16 | Auth MCP | Bearer token di header `Authorization`. Token lewat query string **tidak** didukung. OAuth 2.1 ditunda pasca-MVP |
| D17 | Nama tool MCP | 23 nama tool lama dan argumennya dipertahankan |
| D18 | Mode stdio | HTTP saja (`/api/mcp`), tidak ada command `mcp:stdio` |
| D19 | Push vault | Push ke GitHub dari container memakai deploy key SSH khusus repo vault (read-write) |
| D20 | Harvester | Tetap script kecil di host yang hanya mengirim JSON ke API |

---

## 2. Prinsip

1. **Vault adalah sumber kebenaran.** Isi catatan hanya hidup di file `.md`. Postgres berisi index turunan dan data aplikasi, dan seluruh index bisa dibangun ulang dari vault kapan saja.
2. **Satu logika, banyak pintu.** UI, MCP, API capture, scheduler, dan queue memanggil fungsi domain yang sama. Tidak ada handler atau tool yang punya logika vault sendiri.
3. **Vault boleh berubah dari luar** (Obsidian, `git pull`). Watcher mendeteksi perubahan file dan mengantrikan index ulang.
4. **Satu jalur tulis.** Semua tulis ke vault lewat modul `vault`: validasi path, tulis atomik (file sementara lalu rename), lalu antrikan index ulang.
5. **Ikuti framework dulu.** Pakai fitur bawaan Laravel Rust (auth, guard, queue, scheduler, search, validation, rate limit, processes) sebelum menulis sendiri.

---

## 3. Gambaran sistem

```mermaid
flowchart LR
  subgraph Clients
    BR["Browser / PWA"]
    AI["AI client (Claude, Gemini, dll)"]
    TG["Telegram webhook"]
    WC["Web Clipper / shortcut"]
    HV["Harvester di host"]
    OB["Obsidian desktop"]
  end
  subgraph Compose["Docker Compose: second-brain-app"]
    APP["app: web + api + mcp"]
    Q["queue: queue:work"]
    S["scheduler: schedule:work"]
    W["watcher: vault:watch"]
    PG[("postgres: pgvector/pgvector:pg17")]
  end
  VAULT[("Vaults: bind mount /vaults/<slug> (.md + .git)")]
  BR --> APP
  AI --> APP
  TG --> APP
  WC --> APP
  HV --> APP
  APP --> PG
  Q --> PG
  S --> PG
  W --> PG
  APP --> VAULT
  Q --> VAULT
  S --> VAULT
  W --> VAULT
  OB --> VAULT
```

Satu image (`second-brain-app:prod`) menjalankan semua service dengan command berbeda. Pola ini sudah terbukti di `crypto-rust` [VERIFIED].

---

## 4. Konvensi Laravel Rust yang wajib diikuti

Sumber: `docs/laravel-rust-0.3.0/structure.md`, `.agents/skills/*` [VERIFIED].

**Struktur**
- Nama `[lib]` tetap `app` (`use app::models::...`).
- Setiap modul baru dideklarasikan di `src/lib.rs`, file-nya di `mod.rs`. **Lupa `mod` = file diam-diam tidak dikompilasi**, termasuk `#[job]`, `#[command]`, `#[listener]`, `#[schedule::tasks]`.
- Modul standar: `routes/`, `http/handlers/`, `http/middleware/`, `models/`, `config/`, `console/`, `events/`, `listeners/`, `jobs/`, `services/`, `policies/` (atau policy di file model).
- Fitur besar boleh punya modul sendiri yang menyatukan client, config, middleware, dan job-nya (contoh resmi: `src/billing/`). Kita pakai pola ini untuk `src/vault/` dan `src/mcp/`.
- Dilarang membuat modul `helpers`, `common`, `utils`.

**Handler**
- Satu module per resource, hanya aksi `index`, `create`, `store`, `show`, `edit`, `update`, `destroy`.
- Operasi di luar itu jadi **sub-resource** (contoh: sinkron vault = `vault_syncs::store`, bukan `vault::sync`).
- Handler ramping, logika di modul domain.
- Routes di `web.rs` (session, CSRF, Inertia). Routes di `api.rs` stateless dan otomatis berawalan `/api`.

**Model dan database**
- `#[model]` (jangan derive `Clone/Debug/Serialize` lagi), `#[default]` untuk kolom ber-default, `Option<T>` untuk nullable.
- Model, enum, policy, dan factory dalam satu file `src/models/<model>.rs`, urutan model, policy, factory.
- Query pakai kolom bertipe (`Note::path.eq(..)`). Tulis pakai `create!`/`update!` dengan `#[laravel::input(fills = ...)]`.
- Relasi tidak pernah lazy-load: pakai `.with(...)` atau `with_count`.
- Migrasi berupa file Rust di `database/migrations/`, **forward-only** (tidak ada rollback), dibuat lewat `laravel make:migration`. Tabel framework pakai macro (`laravel::queue::tables!()`, `laravel::cache::tables!()`, `laravel::session::table!()`).

**Validasi, auth, policy**
- Input request lewat `Valid<T>` dan `Query<T>`, bukan extractor Axum mentah.
- UI: session guard. User: `Authenticated(user): Authenticated<User>`. Field `PasswordHash`/`RememberToken` diberi `#[serde(skip)]`.
- API: `RequestGuard` + `Authenticate::via::<ApiTokens>()` untuk bearer token [VERIFIED `authentication.md`].
- Rate limit wajib di login dan endpoint publik (`Throttle::per_minute(..)`).

**Queue dan scheduler**
- Job: struct `#[derive(Queueable)]` dengan `#[job] impl`, menyimpan ID/nilai owned, bukan referensi.
- Callback di jadwal (`src/console/mod.rs`) harus tipis: hanya memanggil command, action, atau job.
- **Scheduler menghitung waktu dalam UTC** [VERIFIED `scheduling.md`]. WIB = UTC+7, tanpa DST.
- `without_overlapping()` butuh cache store bersama (`CACHE_STORE=database`).

**Style Rust**
- Nama domain yang jelas. Fungsi tingkat atas di atas, helper privat di bawah.
- Early return dan `?`, tanpa repository trait atau wrapper spekulatif.
- Komentar hanya untuk alasan yang tidak jelas dari kode.

**Frontend**
- Halaman di `resources/js/pages/<Resource>/<Page>.tsx`, dirender `inertia::render("Notes/Index", props! { .. })`.
- Komponen reusable di `components/`, layout di `layouts/`, tipe bersama di `types/`.
- Selalu `<Link>` dan `<Form>` dari Inertia.
- Tailwind v4 lewat `@theme` di `resources/css/app.css`, **tanpa** `tailwind.config.js`.
- Props diketik eksplisit sesuai `props!` di Rust, dan tidak pernah mengirim field sensitif.

**Test**
- `#[laravel::test]` feature test (`app.get/post`, `acting_as`, `queue::fake()`).
- Job, action, dan logika terjadwal diuji langsung di file test-nya. Jangan menguji perilaku framework.

---

## 5. Struktur direktori

```
second-brain-app/
├── Cargo.toml                    # laravel-rust 0.3, features ["database-postgres", "search"] ("search" aktif di Fase 2)
├── build.rs
├── Dockerfile                    # target dev, builder, prod
├── docker-compose.yml            # postgres, migrate, app, queue, scheduler, watcher
├── docker-compose.dev.yml
├── AGENTS.md  CLAUDE.md          # dari starter, ditambah aturan proyek
├── .agents/skills/               # skill resmi dari starter
├── docs/
│   ├── laravel-rust-0.3.0/       # dokumentasi framework (salinan)
│   ├── adr/                      # ADR-001 stack, ADR-002 search, ADR-003 MCP, ADR-004 vault git
│   └── runbook.md                # deploy, backup, rotasi token, cutover
├── database/
│   ├── migrations/               # file .rs forward-only
│   └── seeders/
├── src/
│   ├── main.rs  lib.rs  app.rs
│   ├── routes/                   # web.rs, api.rs, channels.rs
│   ├── config/                   # database.rs, cors.rs, services.rs, vault.rs, telegram.rs
│   ├── http/
│   │   ├── handlers/             # satu file per resource (bagian 8)
│   │   └── middleware/           # handle_inertia_requests.rs, telegram_secret.rs
│   ├── models/                   # user, api_token, note, note_chunk, note_link, note_task,
│   │                             # automation_run, inbox_item
│   ├── vault/                    # modul fitur: domain vault, bebas dari HTTP
│   │   ├── mod.rs                # Vault (root path) + VaultPath (path tervalidasi)
│   │   ├── files.rs              # list, read, write atomik, append, move, soft delete, mkdir
│   │   ├── frontmatter.rs        # parse/tulis YAML tanpa merusak urutan field
│   │   ├── markdown.rs           # heading, section, block ref, chunking per heading
│   │   ├── patch.rs              # edit per heading / block / field frontmatter
│   │   ├── links.rs              # wikilink + link markdown, resolusi target
│   │   ├── tasks.rs              # checkbox [ ] [x] [/], prioritas, due date
│   │   ├── periodic.rs           # daily/weekly/monthly/quarterly/yearly note
│   │   ├── indexer.rs            # sinkron file -> tabel notes, note_chunks, note_links, note_tasks
│   │   └── git.rs                # status, commit, pull --rebase, push via laravel::process
│   ├── mcp/                      # modul fitur: protokol MCP
│   │   ├── mod.rs                # dispatch JSON-RPC
│   │   ├── protocol.rs           # tipe request/response JSON-RPC dan MCP
│   │   └── tools/                # registry + tool per domain
│   │       ├── mod.rs            # daftar 23 tool: nama, deskripsi, JSON schema, fungsi
│   │       ├── files.rs  editing.rs  search.rs  periodic.rs
│   │       └── graph.rs  capture.rs  maintenance.rs
│   ├── actions/                  # operasi bisnis yang dipakai ulang
│   │   ├── capture.rs            # catatan cepat, web clip, pesan Telegram -> 00_raw/
│   │   ├── vault_lint.rs         # cek frontmatter, INDEX, broken link, orphan, stale project
│   │   ├── inbox_synthesis.rs    # 00_raw/inbox -> 02_wiki
│   │   ├── weekly_review.rs      # statistik task, stalled task, ringkasan LOG
│   │   ├── daily_reminder.rs     # susun dan kirim pesan Telegram
│   │   ├── daily_harvest.rs      # gabung data harvester ke 03_daily
│   │   └── vault_sync.rs         # commit + push harian
│   ├── jobs/                     # index_note.rs, remove_note.rs, rebuild_index.rs, synthesize_inbox.rs
│   ├── services/
│   │   └── embedder.rs           # #[singleton] fastembed, dipasang ke app.search().embed_with
│   ├── console/
│   │   ├── mod.rs                # #[schedule::tasks] (bagian 11)
│   │   ├── vault_create.rs       # vault:create, vault:adopt, vault:list, vault:archive
│   │   ├── vault_watch.rs        # proses panjang: watcher multi-vault (refresh 60s) -> antrikan job index
│   │   ├── vault_index.rs        # index ulang penuh (--vault <slug> opsional)
│   │   ├── vault_lint.rs  inbox_synthesize.rs  review_weekly.rs
│   │   ├── reminder_send.rs  vault_sync.rs  vault_search.rs
│   │   ├── user_create.rs        # buat akun tunggal (tidak ada halaman registrasi)
│   │   └── token_create.rs       # buat api token dengan ability & --vault <slug> wajib
│   ├── events/  listeners/       # NoteWritten -> antrikan IndexNote
│   └── testing.rs
├── resources/
│   ├── views/app.html
│   ├── css/app.css               # Tailwind v4 + @theme
│   └── js/
│       ├── app.tsx
│       ├── layouts/AppLayout.tsx
│       ├── components/           # CommandPalette, GraphCanvas, KanbanBoard, MarkdownView, NoteTree
│       ├── types/
│       └── pages/                # bagian 8
├── public/                       # favicon, manifest.webmanifest, sw.js (PWA)
├── storage/
└── tests/                        # feature test per resource + test action/job
```

---

## 6. Fungsi tiap modul

| Modul | Fungsi | Dipakai oleh |
|---|---|---|
| `vault` | Satu-satunya pintu baca/tulis vault, parsing markdown, sinkron ke tabel index, operasi git | handler, MCP, actions, jobs, console |
| `vault::indexer` | Membaca file lalu memperbarui `notes`, `note_chunks`, `note_links`, `note_tasks` (skip kalau `content_hash` sama) | job `IndexNote`, `vault:index` |
| `mcp` | Menerjemahkan JSON-RPC MCP ke pemanggilan `vault`/`actions`/search | handler `mcp` |
| `actions` | Alur bisnis berlapis (capture, lint, sintesis, review, reminder, harvest, sync) | handler, MCP, console |
| `jobs` | Pekerjaan berat di luar request: embedding, index ulang, sintesis | queue worker |
| `services::embedder` | Model embedding lokal (singleton), dipasang ke search framework | search |
| `console` | Command CLI + jadwal | scheduler, admin |
| `http::middleware` | Verifikasi secret Telegram, shared props Inertia | routes |
| `models` | Tabel aplikasi dan index | semua |

---

## 7. Data model (PostgreSQL)

| Tabel | Kolom utama | Fungsi |
|---|---|---|
| `users` | dari starter | akun tunggal |
| `vaults` | `user_id`, `slug` (unique), `name`, `root_path` (unique, relatif ke `VAULTS_ROOT`), `kind`, `is_default`, `notify_telegram`, `settings` (termasuk opsional `host` override, lihat [ADR-007](adr/ADR-007-vault-host-subdomains.md)), `archived_at` | registry multi-vault |
| `api_tokens` | `user_id`, `name`, `token_hash` (sha256), `abilities` (json: `mcp`, `capture`, `harvest`), `last_used_at` | bearer token, bisa dicabut per token |
| `api_token_vaults` | `api_token_id`, `vault_id`, `abilities` (nullable subset) | grant eksplisit token ke vault (fail closed) |
| `notes` | `vault_id`, `path` (`unique(vault_id, path)`), `title`, `folder`, `frontmatter` (jsonb), `tags` (json), `content_hash`, `modified_at`, `indexed_at` | cermin metadata setiap file `.md` per vault |
| `note_chunks` | `vault_id`, `note_id`, `position`, `heading`, `breadcrumb`, `content`, `embedding vector(384)` | `#[model(searchable(embedding(dimensions = 384)))]`, composite FK ke `notes` |
| `note_links` | `vault_id`, `source_note_id`, `target_path`, `target_note_id` (nullable), `line`, `context` | backlinks, outlinks, graph, broken link per vault |
| `note_tasks` | `vault_id`, `note_id`, `line`, `text`, `status` (todo/in_progress/done), `priority`, `due_on` | Kanban, review mingguan, reminder per vault |
| `inbox_items` | `vault_id`, `note_id`, `status`, `synthesized_into`, `processed_at` | status sintesis `00_raw/inbox` per vault |
| `automation_runs` | `vault_id` (nullable), `name`, `trigger` (schedule/manual), `status`, `started_at`, `finished_at`, `summary`, `output` | halaman Automations per vault |
| `mcp_audit_logs` | `vault_id`, `api_token_id` (nullable), `tool`, `ok`, `error_code`, `created_at` | jejak audit tool MCP tanpa argumen/isi catatan |
| `sessions`, `cache`, `jobs`, `failed_jobs` | macro framework | session, lock scheduler, queue |

Migrasi pertama wajib memanggil `tx.schema().ensure_vector_extension()` [VERIFIED `schema.md`, ADR-002]. Temuan Spike B: `#[search(full_text)]` pada `database` engine menghasilkan `to_tsvector('english', ...)` di PostgreSQL dan tidak memakai index `.language("simple")` (lihat `docs/adr/ADR-002-search.md`) [VERIFIED].

Kontrak aturan: tabel `note*` hanya ditulis oleh `vault::indexer`. Kalau tabel dihapus, `vault:index` membangun ulang semuanya dari vault.

---

## 8. Routes, handler, dan halaman

**`src/routes/web.rs`** (session + CSRF + Inertia, semua di belakang `Authenticate` kecuali login)

| Route | Handler | Halaman |
|---|---|---|
| `GET /login`, `POST /login`, `DELETE /logout` | `sessions::create/store/destroy` (`#[laravel::auth::page(login)]`, throttle) | `Auth/Login` |
| `GET /`, `/notes`, `/graph`, ... | `vaults::redirect_legacy` | redirect ke `/v/{default_slug}/...` (atau `/vaults`) |
| `GET /vaults`, `GET /vaults/create`, `POST /vaults`, `PUT /vaults/{vault}`, `POST /vaults/{vault}/archive` | `vaults::index/create/store/update/archive` | `Vaults/Index`, `Vaults/Create` |
| `GET /v/{slug}/dashboard` | `dashboard::show` | `Dashboard/Show` (stats vault) |
| `GET /v/{slug}/notes`, `/notes/create`, `POST /v/{slug}/notes` | `notes::index/create/store` | `Notes/Index`, `Notes/Create` |
| `GET /v/{slug}/notes/{note}`, `/edit`, `PUT`, `DELETE` | `notes::show/edit/update/destroy` | `Notes/Show`, `Notes/Edit` |
| `GET /v/{slug}/graph` | `graph::show` | `Graph/Show` |
| `GET /v/{slug}/tasks`, `PUT /v/{slug}/tasks/{note_task}` | `tasks::index/update` | `Tasks/Index` (Kanban) |
| `GET /v/{slug}/search` | `search::index` (`Query<SearchQuery>`) | dipakai CommandPalette (partial reload) |
| `GET /v/{slug}/integrations` | `integrations::index` | `Integrations/Index` (panduan MCP) |
| `GET /api-tokens`, `POST /api-tokens`, `DELETE /api-tokens/{api_token}` | `api_tokens::index/store/destroy` | `ApiTokens/Index` (wajib pilih vault) |
| `GET /v/{slug}/automations`, `POST /v/{slug}/automations` | `automation_runs::index/store` (trigger manual) | `Automations/Index` |
| `POST /v/{slug}/vault-syncs` | `vault_syncs::store` | tombol sinkron manual |
| `POST /v/{slug}/index-rebuilds` | `index_rebuilds::store` | tombol index ulang |

**`src/routes/api.rs`** (stateless, prefix `/api`)

| Route | Guard / middleware | Handler |
|---|---|---|
| `POST /api/v/{slug}/mcp` | `ApiTokens` + `ResolveVault` + ability `mcp` | `mcp::store` (per vault; `/api/mcp` alias single-grant) |
| `GET /api/v/{slug}/mcp` | sama | `mcp::show` (405, server tidak membuka stream) |
| `POST /api/v/{slug}/captures` | `ApiTokens` + `ResolveVault` + ability `capture`, throttle | `captures::store_vault` (alias `/api/v1/captures`) |
| `POST /api/v/{slug}/web-clips` | `ApiTokens` + `ResolveVault` + ability `capture`, throttle | `web_clips::store_vault` (alias `/api/v1/web-clips`) |
| `POST /api/v/{slug}/daily-harvests` | `ApiTokens` + `ResolveVault` + ability `harvest` | `daily_harvests::store_vault` (alias `/api/v1/daily-harvests`) |
| `POST /api/v1/webhooks/telegram` | `TelegramSecret` + throttle | `telegram_webhooks::store` (routing via prefix/default) |
| `GET /up` | publik | health bawaan framework |

Catatan path catch-all: note diakses lewat ID tabel `notes` (`/notes/{note}`), bukan path file di URL, supaya mengikuti route model binding standar.

---

## 9. Arsitektur MCP

```mermaid
flowchart LR
  C["AI client"] -->|"POST /api/mcp, Authorization: Bearer"| G["ApiTokens guard + ability mcp"]
  G --> H["handlers::mcp::store"]
  H --> D["mcp::dispatch"]
  D -->|"initialize, ping, tools/list"| R["mcp::tools registry"]
  D -->|"tools/call"| T["fungsi tool"]
  T --> V["vault / actions / NoteChunk::search"]
```

- **Transport:** Streamable HTTP. Setiap `POST` dibalas `application/json` (semua tool bersifat request-response). Tidak ada endpoint SSE lama `/sse`.
- **Method:** `initialize`, `notifications/initialized`, `ping`, `tools/list`, `tools/call`. Method lain dibalas error JSON-RPC `-32601`.
- **Session:** stateless. Header `Mcp-Session-Id` tidak diwajibkan [VERIFIED di Spike C dengan `mcp==1.30.0`, lihat `docs/adr/ADR-003-mcp.md`].
- **Registry:** setiap tool punya nama, deskripsi, JSON schema input, dan fungsi async. Validasi argumen dilakukan sebelum fungsi dipanggil, dan argumen tidak valid dibalas `isError: true`.
- **Hasil:** `content: [{type: "text", text: <json>}]` plus `structuredContent: {"result": <nilai>}`.
- **Error:** error protokol jadi error JSON-RPC. Error domain (file tidak ada, path ditolak) jadi hasil tool `isError: true`.
- **Daftar tool (D8):** `list_files_in_vault`, `list_files_in_dir`, `get_file_contents`, `batch_get_file_contents`, `get_frontmatter`, `put_content`, `append_content`, `patch_content`, `delete_file`, `move_file`, `create_dir`, `git_sync`, `simple_search`, `complex_search`, `search_by_tag`, `get_periodic_note`, `get_recent_periodic_notes`, `get_recent_changes`, `hybrid_search`, `get_backlinks`, `get_outlinks`, `rebuild_search_index`, `capture_inbox_note`.
- **Implementasi:** JSON-RPC ditulis sendiri di dalam handler Laravel. Alasannya: router Laravel Rust tidak mendokumentasikan cara memasang Tower service mentah, sedangkan transport HTTP SDK `rmcp` berbentuk service [VERIFIED di `docs/adr/ADR-003-mcp.md`].

---

## 10. Arsitektur search

- `NoteChunk` adalah model searchable bawaan framework: `#[search(weight = 3)] heading`, `#[search(full_text)] content`, `#[search(filterable)] note_id`.
- Engine `database` (Postgres + pgvector). Index vektor via `table.vector("embedding", 384).index()` (HNSW) [VERIFIED `search.md`, `schema.md`].
- Embedder: `services::embedder` (fastembed, CPU) dipasang lewat `app.search().embed_with(..)`. Embedding dijalankan sebagai blocking work (`tasks.md`) dan di job queue, bukan di request.
- Mode pencarian: `.search(q)` (teks), `.semantic()`, `.hybrid().weights(1 - alpha, alpha)` untuk parameter `alpha` milik tool `hybrid_search` [VERIFIED API di ADR-002: `weights` menolak `0.0`, jadi `alpha == 0.0` dan `1.0` dirutekan ke text/semantic murni; `min_similarity` default `0.4` perlu diturunkan saat Fase 2].
- **Pemilihan model:** `embed_with` hanya menerima daftar teks, tanpa membedakan query dan dokumen. Model keluarga e5 butuh prefix `query:`/`passage:`, jadi tidak cocok. Model terpilih: `ParaphraseMLMiniLML12V2` (`fastembed 7.8.2`, 384 dimensi, tanpa prefix) [VERIFIED di Spike A: 12-21 ms/dokumen, 4-5 ms/query, 3/3 query uji lintas bahasa top-1, lihat `docs/adr/ADR-002-search.md`].
- `simple_search`, `complex_search`, `search_by_tag` memakai query biasa ke tabel `notes`/`note_chunks`. `get_backlinks`/`get_outlinks` memakai `note_links`.

---

## 11. Otomasi dan jadwal

Semua jadwal di `src/console/mod.rs`, waktu dalam UTC, setiap entri `.without_overlapping()`, dan setiap run dicatat per vault di `automation_runs`. Command otomasi (`reminder:send`, `vault:sync`, `vault:lint`, `inbox:synthesize`, `review:weekly`, `vault:index`, `vault:search`) menerima `--vault <slug>`; tanpa `--vault`, command memproses seluruh vault aktif secara berurutan (`reminder:send` hanya untuk vault dengan `notify_telegram = true`).

| Command | Action | Jadwal (UTC) | Waktu WIB |
|---|---|---|---|
| `reminder:send` | `daily_reminder` (Telegram) | `daily_at("01:00")` | 08:00 setiap hari |
| `vault:sync` | `vault_sync` (commit + pull --rebase + push) | `daily_at("16:00")` | 23:00 setiap hari |
| `vault:lint` | `vault_lint` | `daily_at("20:00")` | 03:00 setiap hari |
| `inbox:synthesize` | `inbox_synthesis` | `hourly()` | setiap jam |
| `review:weekly` | `weekly_review` | `weekly_on(Weekday::Sunday, "13:00")` | Minggu 20:00 |
| `vault:index` | rebuild penuh (`--vault` opsional) | manual / tombol UI | - |
| `vault:create` / `vault:adopt` / `vault:list` / `vault:archive` | lifecycle registry vault | CLI admin | - |
| `vault:watch` | watcher multi-vault (refresh 60 detik) | service compose sendiri | terus berjalan |

**Harvester:** tetap berjalan di host via cron (karena membaca repo dan transcript di host). Ia hanya mengirim JSON `{date, items: [{source, text, ref}]}` ke `POST /api/v1/daily-harvests`. Penggabungan dan deduplikasi ke `03_daily/YYYY-MM-DD.md` dikerjakan `actions::daily_harvest` di app.

---

## 12. Docker Compose

| Service | Command | Catatan |
|---|---|---|
| `postgres` | image `pgvector/pgvector:pg17` | DB `second_brain`, volume `postgres_data`, healthcheck `pg_isready`. Tidak expose port ke host |
| `migrate` | `/app/second-brain-app migrate --force` | sekali jalan, tunggu postgres healthy |
| `app` | `/app/second-brain-app` | `127.0.0.1:8098`, healthcheck `/up`, jaringan `cloudflare_net` untuk tunnel |
| `queue` | `queue:work` | embedding dan index |
| `scheduler` | `schedule:work` | jadwal bagian 11 |
| `watcher` | `vault:watch` | pantau semua vault aktif di `/vaults` (refresh 60 detik) |

- Jaringan: `second_brain_net` (internal) + `cloudflare_net` (eksternal, hanya `app`).
- Volume: `postgres_data`, `app_storage`, `fastembed_cache` (cache model, dibagi `app` dan `queue`), bind `${VAULTS_HOST_ROOT:-./vaults}:/vaults` (`VAULTS_ROOT=/vaults`).
- Container berjalan sebagai uid 1000 (sama dengan pemilik vault di host) [VERIFIED di Spike D, `docs/adr/ADR-004-vault-git.md`]. Image runtime berisi `git` dan `openssh-client`; untuk `fastembed`/`ort-sys` di Fase 2, `Dockerfile` memakai base image `trixie` (`docs/adr/ADR-001-stack.md`). Kredensial push vault memakai deploy key SSH (D19) yang di-mount read-only ke `/home/appuser/.ssh/` (disiapkan sebelum cutover).
- Batas resource per service (`mem_limit`: `2048m` untuk `app` & `queue` karena peak VmHWM `ParaphraseMLMiniLML12V2` ~1019 MiB, `512m` `postgres`, `256m` `scheduler` & `watcher`).
- Database, volume, jaringan, dan nama container (`second_brain_*`) terpisah total dari `crypto-rust`.

---

## 13. Fase dan gate

Setiap fase baru selesai kalau gate kualitas lulus **di dalam Docker**: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `npm run types:check`, `npm run check`, `npm run build`.

| Fase | Isi | Gate |
|---|---|---|
| **0. Fondasi + spike** | `git init` repo `second-brain-app`, kembalikan scaffold ke `database-postgres`, compose dengan `postgres` pgvector, ADR-001..004. Spike: (a) embedder 384 dimensi via `embed_with` + `.hybrid()` `[VERIFIED: ADR-002]`, (b) full-text SQL config `[VERIFIED: ADR-002, emits 'english']`, (c) `POST /api/mcp` dengan SDK `mcp==1.30.0` `[VERIFIED: ADR-003]`, (d) bind mount vault + `git push` uid 1000 + `fastembed` di image prod `[VERIFIED: ADR-004]` | **LULUS**: 4 spike terbukti, ADR-001..004 tertulis, stack compose sehat di `127.0.0.1:8098` |
| **1. Domain vault + index** | `src/vault/*`, model `Note`, `NoteLink`, `NoteTask`, job `IndexNote`, command `vault:index` dan `vault:watch` `[VERIFIED]` | **LULUS**: 19 test lulus (9 `vault_core` + 7 `vault_indexer` + unit/starter), `vault:index` + live `watcher` E2E terverifikasi pada vault simulasi Obsidian |
| **2. Search** | `NoteChunk` searchable, `ParaphraseMLMiniLML12V2` embedder, chunker per heading, `vault:search` `[VERIFIED]` | **LULUS**: 25 test lulus (termasuk 6 `vault_search` + verifikasi 384-d embedding Postgres), evaluasi live 12 catatan dwibahasa (37 chunk, Top-1 12/13 = 92.3%, Top-3 13/13 = 100%) |
| **3. Auth + API + MCP** | login session, `user:create`, `token:create`, `api_tokens` + `ApiTokens` bearer guard + ability middleware, capture/web-clip/Telegram webhook, `/api/mcp` stateless Streamable HTTP + 23 tool MCP `[VERIFIED]` | **LULUS**: 34 test Rust + frontend checks/build lulus di Docker, uji HTTP auth/capture/webhook + E2E live Python MCP SDK (`mcp` streamablehttp_client, 23/23 tool) lulus |
| **4. UI** | `AppLayout`, Dashboard, Notes (Tree/Show/Create/Edit + MarkdownView), Graph (`GraphCanvas`), Tasks (`KanbanBoard`), `CommandPalette`, Integrations, ApiTokens, PWA (`manifest.webmanifest` + `sw.js`) `[VERIFIED]` | **LULUS**: 41 test Rust + `types:check` / `vp check` / `vp build` lulus di Docker; uji live prod Docker (Inertia SSR/CSR 9 halaman, Notes CRUD, Task Kanban toggle `.md`, hybrid `/search`, ApiTokens one-time flash, aset Vite & PWA) lulus |
| **5. Otomasi** | `automation_runs`, `inbox_items`, 6 actions (`vault_lint`, `inbox_synthesis`, `weekly_review`, `daily_reminder`, `daily_harvest`, `vault_sync`), job `SynthesizeInbox`, 5 command + jadwal UTC, `POST /api/v1/daily-harvests`, halaman `Automations/Index` `[VERIFIED]` | **LULUS**: 51 test Rust + `types:check` / `vp check` / `vp build` lulus di Docker; uji live prod Docker (`schedule:list` 5 task, semua 5 command CLI, harvester dedup, `GET/POST /automations`, container `scheduler`) lulus |
| **6. Cutover** | migrasi file vault lokal (hapus symlink `00_inbox` + `scripts/`, rapikan docs ke `00_raw/inbox/`), perbaikan parser `file://` + `vault_lint`, `scripts/host_harvester.py`, `docker-compose.prod.yml`, `docs/runbook.md` `[VERIFIED lokal]`; eksternal (`git push`, Cloudflare Tunnel, rotasi token, arsipkan repo lama) menunggu konfirmasi user | **SIAP CUTOVER (Lokal LULUS)**: 52 test Rust + `vp check`/`build` lulus, `vault:index --force` (91 note, 646 chunk, 144 link, 381 task) + `vault:lint` (`broken_links: 0`, `stale_projects: 0`) |

---

## 14. Risiko

| Risiko | Mitigasi |
|---|---|
| Laravel Rust masih sangat muda (0.3), API bisa berubah | Pin versi di `Cargo.lock`, baca `upgrade.md` sebelum upgrade, logika domain di `src/vault/` tanpa ketergantungan framework sejauh mungkin |
| Model embedding multilingual tanpa prefix tidak tersedia atau kualitas buruk | Spike Fase 0, alternatif: embedder custom yang membedakan query/dokumen di luar `embed_with` |
| Urutan hybrid search berbeda dari harapan | Evaluasi query nyata di Fase 2, atur `weights` dan `min_similarity` |
| Commit hanya sekali sehari: perubahan siang hari belum tercatat di git | Diterima (D12). Volume vault tetap di disk host dan ikut backup host |
| Konflik `git pull --rebase` dengan perubahan dari Obsidian/perangkat lain | `vault_sync` membatalkan rebase saat konflik, mencatat run gagal, dan mengirim notifikasi Telegram |
| Watcher kehilangan event (bind mount, editor menulis via rename) | `vault:index` tetap dijadwalkan sebagai jaring pengaman (skip file tanpa perubahan hash) |
| Kebocoran token | Token disimpan sebagai hash, ability per token, rotasi saat cutover, tidak ada token di bundle frontend |

---

## 15. Perubahan dari v1

- Tidak ada lagi Cargo workspace `crates/`. Diganti modul fitur `src/vault/` dan `src/mcp/` sesuai konvensi resmi.
- SQLite + `sqlite-vec` + FTS5 + RRF buatan sendiri diganti **search bawaan framework di Postgres + pgvector**.
- Tidak ada port 1:1, contract test terhadap server lama, atau jalan paralel dengan script lama.
- Endpoint MCP pindah ke `/api/mcp`. Transport SSE lama dan token query string dihapus.
- Auto-commit per tulis diganti commit harian 23:00 WIB.
- Index menjadi tabel model (`notes`, `note_chunks`, `note_links`, `note_tasks`), sehingga Kanban, graph, dan backlinks cukup query database.

---

## 16. Peningkatan Memori Lintas-Agent & Observabilitas

- **MCP Surface (26 tools):** Mempertahankan kompatibilitas penuh 23 tool baseline dan menambah 3 tool aditif: `recall_context` (read-only composite brief: `ACTIVE_STATE.md`, handoff terbaru, dan pencarian topik), `save_session_note` (catatan episodik `handoff` / `lesson` di `01_projects/<slug>/handoffs/` atau `00_raw/handoffs/` dengan `auto_synthesize: false`), dan `lint_vault` (inspeksi hygiene read-only). `initialize.instructions` menyuntikkan ringkasan `AGENTS.md` + arahan `recall_context` (maks 2.000 karakter).
- **Presisi Pencarian & Embedding:** `hybrid_search` mendukung filter opsional (`folder`, `exclude_archive` default `true`, `tag`, `modified_within_days`, `exclude_statuses` default `["superseded", "archived"]`, `dedupe_by_note` default `true`, `recency_boost` default `false`) dan menyertakan `modified_at`, `tags`, `status` pada `SearchHit`. Breadcrumb chunk diperkaya dengan `folder`, `title`, dan `tags`.
- **Reliabilitas & Retensi:** `get_file_contents` mendukung `include_hash: true` (opt-in), sedangkan `put_content`/`patch_content` mendukung `expected_hash` dan mengembalikan `content_hash`. Scheduler menjalankan `vault:index` setiap 6 jam dan `audit:prune` harian (retensi 30 hari untuk `mcp_audit_logs`), sementara halaman Integrations menampilkan ringkasan pemakaian MCP per vault.

## 17. Pertanyaan terbuka

Tidak ada pertanyaan terbuka saat ini.
