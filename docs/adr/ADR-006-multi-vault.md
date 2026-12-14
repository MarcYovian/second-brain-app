# ADR-006: Arsitektur Multi-Vault (1 Proses, 1 Database, Isolasi Per-Vault)

## Status

Accepted (2026-12-14)

## Tanggal

2026-12-14

## Konteks

Pada implementasi awal, `second-brain-app` hanya mengenal satu vault global lewat env `VAULT_PATH`, dan seluruh tabel data (`notes`, `note_chunks`, `note_links`, `note_tasks`, `inbox_items`, `automation_runs`, `oauth_auth_codes`, `oauth_refresh_tokens`) tidak memiliki kolom kepemilikan vault. Akibatnya, satu instance aplikasi tidak dapat melayani lebih dari satu vault (misalnya `personal` dan `work`) tanpa memisahkan container dan database.

Untuk lingkungan homelab single-user (`vaults.user_id`), dibutuhkan arsitektur multi-vault dalam satu proses Rust dan satu database PostgreSQL dengan jaminan isolasi data yang ketat antar vault.

## Keputusan

1. **Pemilihan Vault Lewat URL, Bukan Argumen Tool:**
   - Endpoint MCP dipisah per vault menjadi `/api/v/{slug}/mcp` (dan endpoint API lain di bawah `/api/v/{slug}/...`, serta web UI di `/v/{slug}/...`).
   - Tool MCP tidak menerima parameter `vault`. Dengan demikian, batas akses ditegakkan oleh server berdasarkan URL dan grant token, bukan oleh model LLM atau prompt dari isi catatan.
   - Endpoint lama `/api/mcp` dipertahankan sebagai alias kompatibilitas hanya jika token memiliki tepat satu grant vault; jika token memiliki 0 atau lebih dari 1 grant, server menolak dengan `400 Bad Request`.

2. **Grant Pivot (`api_token_vaults`) & Fail-Closed Authorization:**
   - Tabel `api_token_vaults` memetakan relasi many-to-many antara `api_tokens` dan `vaults`, dengan kolom `abilities` (JSONB nullable) untuk pembatasan hak akses per vault (`effective abilities = pivot.abilities ?? token.abilities`).
   - Token tanpa grant ke vault tidak dapat mengakses vault mana pun (fail closed).

3. **Respons 404 Identik (Bukan 403) untuk Pencegahan Enumerasi Slug:**
   - Middleware `ResolveVault` mengembalikan `404 Not Found` secara seragam apabila `{slug}` tidak valid, vault tidak ditemukan atau diarsipkan (`archived_at IS NOT NULL`), token tidak memiliki grant ke vault tersebut, atau pemilik session web tidak cocok dengan `vault.user_id`. Hal ini mencegah enumerasi keberadaan slug vault.

4. **Composite Foreign Keys & Scoped Data Layer (`VaultContext` + `scope.rs`):**
   - Tabel `vaults` memiliki partial unique index `vaults_one_default ON vaults(user_id) WHERE is_default` untuk menjamin maksimal satu vault default per user.
   - Pada `notes`, constraint global `unique(path)` diganti dengan `unique(vault_id, path)` dan `unique(vault_id, id)`.
   - Tabel anak (`note_chunks`, `note_links`, `note_tasks`, `inbox_items`) menambahkan kolom `vault_id NOT NULL` dan composite foreign key ke `notes(vault_id, id)` agar relasi lintas vault ditolak di level database.
   - Untuk `note_links.target_note_id` yang bersifat nullable, composite foreign key `(vault_id, target_note_id) REFERENCES notes(vault_id, id)` menggunakan `ON DELETE SET NULL (target_note_id)` (PostgreSQL 15+) sehingga penghapusan target note hanya mengosongkan `target_note_id` tanpa melanggar constraint `vault_id NOT NULL`, dan `MATCH SIMPLE` tetap mengizinkan broken link (`target_note_id IS NULL`).
   - Akses data di aplikasi wajib melalui `VaultContext` (dengan konstruktor `pub(crate)` yang hanya dibuat setelah otorisasi) dan helper ter-scope di `src/vault/scope.rs`. Kepatuhan dijaga lewat CI guard (`rg`) yang melarang query model tak ter-scope di luar `src/vault/scope.rs`.

5. **Migrasi Forward-Only 3 Langkah:**
   - Langkah 1 (`create_vaults_and_grants`): membuat `vaults`, `api_token_vaults`, `mcp_audit_logs`, dan menambahkan kolom `vault_id` nullable ke tabel existing.
   - Langkah 2 (`backfill_default_vault`): jika tabel `users` sudah memiliki user, membuat vault default `personal` (`root_path = 'personal'`, `is_default = true`, `notify_telegram = true`), mengisi `vault_id` pada seluruh baris existing, dan memberi grant `personal` ke seluruh `api_tokens` lama. Jika `users` kosong (misalnya database test baru), langkah ini dilewati dengan aman.
   - Langkah 3 (`enforce_vault_scoping`): menerapkan `NOT NULL` (kecuali `automation_runs.vault_id` yang tetap nullable untuk run global), mengganti unique constraint `notes`, dan memasang composite foreign keys serta index.

6. **Keamanan Path & Provisioning Atomik (`VAULTS_ROOT`):**
   - Konfigurasi runtime berpindah ke `VAULTS_ROOT` (default `/vaults`); `VAULT_PATH` hanya dipertahankan sebagai fallback bootstrap/adopsi.
   - `VaultRecord::open_fs` menggabungkan `VAULTS_ROOT` dengan `root_path` relatif, melakukan canonicalize, dan menolak path atau symlink yang keluar dari `VAULTS_ROOT`.
   - `provision_vault` menurunkan slug dari nama (`[a-z0-9-]`, panjang 2-32), menolak slug terlarang (`api`, `v`, `new`, `admin`, `default`, `oauth`, `up`, `assets`) dan folder yang sudah ada, menulis template PARA ter-embed secara atomik melalui direktori sementara lalu `rename`, melakukan `git init` pada branch `main` dengan commit awal, serta membersihkan direktori jika insert database gagal.

## Konsekuensi

- Satu instance `second-brain-app` dan satu PostgreSQL dapat melayani banyak vault dengan isolasi logis yang ditegakkan oleh database constraint, `VaultContext`, `scope.rs`, dan grant token.
- Residual risk: karena seluruh vault berbagi satu proses dan satu instance PostgreSQL, bug pada layer scoping berpotensi menyebabkan kebocoran lintas vault. Mitigasi berlapis diterapkan lewat composite FK, larangan query langsung di luar `scope.rs`, pemeriksaan IDOR pada route berbasis id, dan test isolasi lintas vault (serta opsi Postgres RLS pada fase lanjutan).
- Deploy memerlukan pemindahan mount volume dari `/vault` tunggal ke `VAULTS_ROOT` (`/vaults`) dengan subdirektori per vault.
