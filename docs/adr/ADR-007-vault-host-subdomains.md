# ADR-007: Host-Based Subdomain Vault Routing (`VAULT_HOST_SUFFIX`)

## Status

Accepted (2026-12-22)

## Tanggal

2026-12-22

## Konteks

Pada [ADR-006](ADR-006-multi-vault.md) dan perbaikan path-specific RFC 9728 (`PR #20`), setiap vault sudah memiliki endpoint MCP dan OAuth metadata terpisah di satu origin (`/api/v/{slug}/mcp`). Namun **Gemini Web** membatasi maksimal **1 custom MCP connector per origin/host**. Ketika vault pertama sudah terhubung, menambahkan vault kedua di host yang sama ditolak dengan error *"MCP sudah terkoneksi"*.

## Keputusan

1. **Resolusi host dinamis tanpa hardcode nama vault (`src/vault/host.rs`):**
   - Menambahkan env var opsional `VAULT_HOST_SUFFIX` (misalnya `-brain.example.com`).
   - Pola 1 tingkat subdomain (`<slug>-brain.example.com`) dipilih agar otomatis tercakup oleh Universal SSL gratis Cloudflare (`*.example.com`). Jika di masa depan menggunakan reverse proxy dengan sertifikat custom 2 tingkat, cukup ubah env menjadi `.brain.example.com`.
   - Mendukung override eksplisit per vault lewat key JSONB `vaults.settings.host` (tanpa migrasi database).
   - Resolusi selalu membaca daftar vault aktif dari database (`VaultRecord::list_active()`), sehingga setiap vault baru langsung aktif di subdomain-nya tanpa restart container maupun perubahan kode.
2. **Fail-closed terhadap subdomain wildcard liar (`RejectUnknownVaultHost`):**
   - Ketika `VAULT_HOST_SUFFIX` diset, setiap host yang tidak cocok dengan host utama (`APP_URL`), `settings.host`, maupun `<slug><VAULT_HOST_SUFFIX>` milik vault aktif mengembalikan `404` pada seluruh route (termasuk `/.well-known/*`, `/login`, `/oauth/*`, `/api/*`).
   - Ini memungkinkan penggunaan 1 rule wildcard Cloudflare Tunnel (`*.example.com`) secara aman tanpa membuka permukaan baru.
3. **Pembatasan permukaan Web UI pada subdomain (`RestrictWebToPrimaryHost`):**
   - Subdomain vault hanya melayani endpoint MCP, OAuth (`/.well-known/*`, `/login`, `/oauth/authorize`, `/oauth/token`, `/oauth/register`), dan `GET /` (redirect `302` ke `{APP_URL}/v/{slug}/dashboard`).
   - Seluruh halaman Web UI (`/v/*`, `/vaults/*`, `/api-tokens`, `/notes/*`) mengembalikan `404` pada subdomain vault agar manajemen tetap terpusat di host utama.
4. **Isolasi ketat API & OAuth lintas subdomain:**
   - Root `/.well-known/oauth-protected-resource` mengembalikan `200` (`resource = https://{host}/api/mcp`) **hanya** pada subdomain vault yang valid; pada host utama tetap `404` untuk mempertahankan path-specific discovery (`PR #20`).
   - `ResolveHostOrLegacyVault` mewajibkan baris grant `api_token_vaults` untuk vault milik host tersebut (`404` bila tidak ada grant; tidak pernah fallback ke single-grant vault lain).
   - `oauth::token` mewajibkan `auth_code.vault_id == host_vault.id` dan `rt.vault_id == host_vault.id` meskipun parameter `resource` tidak dikirim.
5. **Cookie session tetap host-only:**
   - Tidak mengaktifkan `SESSION_DOMAIN=.example.com` secara default agar cookie session Second Brain tidak terekspos ke subdomain aplikasi lain. Karena halaman `/login` dan `/oauth/authorize` standalone dan menggunakan `Redirect::intended`, user cukup login sekali per subdomain saat consent OAuth.

## Konsekuensi

- Gemini Web dapat menghubungkan banyak vault secara bersamaan (`https://<slug>-brain.example.com/api/mcp`) dalam 1 container dan 1 database Postgres.
- Disarankan membuat 1 OAuth Client terpisah per vault di `/integrations` agar pencabutan akses satu vault tidak memutus vault lain.
- Jika `VAULT_HOST_SUFFIX` dikosongkan, seluruh perilaku kembali identik dengan single-host mode sebelumnya (100% backward compatible).
