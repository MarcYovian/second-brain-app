# ADR-005: Co-hosted OAuth 2.1 + PKCE Authorization Server untuk MCP Clients

## Status

Accepted (2026-12-14)

## Tanggal

2026-12-14

## Konteks

[ADR-003](ADR-003-mcp.md) awalnya mengautentikasi `POST /api/mcp` secara eksklusif menggunakan Static Bearer Token (`Authorization: Bearer <token>` via `ApiTokens` guard). Namun konektor MCP berbasis web seperti **Gemini Web**, **Claude Web**, dan **ChatGPT Custom MCP** tidak menyediakan kolom header `Authorization` statis dan mensyaratkan autentikasi **OAuth 2.1** sesuai spesifikasi resmi MCP (`authorization`).

Di lingkungan homelab single-user, menambah Identity Provider eksternal (misalnya Keycloak atau Authentik) akan menambah container, konsumsi RAM, serta duplikasi akun.

## Keputusan

1. **Co-hosted Authorization Server ringan di `second-brain-app`:**
   - Menambahkan 3 tabel Postgres (`oauth_clients`, `oauth_auth_codes`, `oauth_refresh_tokens`), di mana seluruh `client_secret`, `code`, dan `refresh_token` disimpan sebagai SHA-256 hex digest.
   - Halaman consent Inertia (`GET/POST /oauth/authorize`) memakai session autentikasi web yang sudah ada (`/login` + `Redirect::intended`). Saat request berasal dari visit Inertia (`X-Inertia`), server membalas `inertia::location(...)` (`409 Conflict` + `X-Inertia-Location`) agar redirect keluar ke URI eksternal Google/Claude bebas error CORS.
2. **Kepatuhan Standar MCP (RFC 9728, RFC 8414, RFC 8707, PKCE S256):**
   - Middleware `McpWwwAuthenticate` menyisipkan header `WWW-Authenticate` berparameter `resource_metadata` pada respons `401` dan `403` dari `/api/mcp`.
   - Metadata publik dilayani secara path-specific di `/.well-known/oauth-protected-resource/api/mcp`, `/.well-known/oauth-protected-resource/api/v/{slug}/mcp`, dan `/.well-known/oauth-authorization-server` (root `/.well-known/oauth-protected-resource` mengembalikan `404` agar klien mengikuti header `WWW-Authenticate`).
   - `POST /oauth/token` mendukung `authorization_code` (wajib PKCE `S256`, single-use code atomik) dan `refresh_token` (token rotation otomatis), serta validasi `resource` (RFC 8707).
3. **Integrasi Reuse dengan `api_tokens` & Static Token Backward Compatibility:**
   - Access token OAuth berumur pendek (`3600s`) diterbitkan sebagai baris `api_tokens` dengan ability `["mcp"]`, sehingga guard `ApiTokens`, middleware `RequireMcpAbility`, dan rate limiting `/api/mcp` terpakai ulang tanpa duplikasi.
   - Static Bearer Token dari `/api-tokens` tetap bekerja penuh untuk client CLI/IDE.
   - Menghapus OAuth client via `DELETE /oauth-clients/{o_auth_client}` langsung mencabut seluruh `api_tokens` aktif dan `oauth_refresh_tokens` miliknya.
4. **Kontrol DCR (`OAUTH_ALLOW_DCR=false` default):**
   - Client didaftarkan secara eksplisit lewat `/integrations` (`Client ID` + `Client Secret` + exact-match `Redirect URI`), sesuai UI konfirmasi Gemini Web. Endpoint `POST /oauth/register` (RFC 7591) tetap tersedia dan hanya aktif bila `OAUTH_ALLOW_DCR=true`.
5. **Kepercayaan Reverse Proxy (`middleware.trust_proxies(["*"])`):**
   - Karena Cloudflare Tunnel meneruskan traffic ke container `app` melalui HTTP internal, `src/app.rs` mengaktifkan `middleware.trust_proxies(["*"])` agar `X-Forwarded-Proto: https` dan `X-Forwarded-For` dipertahankan oleh `url::to(...)` serta rate limiter.

## Konsekuensi

- Klien MCP web (Gemini Web, Claude Web, ChatGPT) dan klien CLI/IDE dapat terhubung ke endpoint `/api/mcp` yang sama tanpa container IdP terpisah.
- URL aplikasi harus selalu diakses lewat proxy terpercaya dengan `APP_URL=https://...` agar seluruh metadata OAuth dan challenge `WWW-Authenticate` konsisten berawalan `https://`.
