# ADR-003: Protokol MCP Streamable HTTP di Dalam Handler Laravel Rust

## Status

Accepted (2026-12-12)

## Tanggal

2026-12-12

## Konteks

AI client (Claude, Gemini, dll) terhubung ke Second Brain lewat protokol MCP over HTTP. Router Laravel Rust belum mendokumentasikan cara memasang Tower service mentah dari SDK eksternal seperti `rmcp`. Di sisi lain, 23 tool Second Brain semuanya bersifat request-response tanpa streaming panjang, dan perlu berbagi middleware auth (`RequestGuard`) yang sama dengan API capture.

## Keputusan

1. **Dispatcher JSON-RPC 2.0 ditulis sendiri di `src/mcp/`** dan dipanggil dari handler Laravel standar (`src/http/handlers/mcp.rs`) pada route `/api/mcp` di `src/routes/api.rs`.
2. **Mode stateless Streamable HTTP:**
   - `POST /api/mcp`: membalas notifikasi (tanpa `id`, mis. `notifications/initialized`) dengan `202 Accepted` dan body kosong, serta membalas request JSON-RPC dengan `200 OK` JSON (`content` + `structuredContent`). Method tidak dikenal membalas error JSON-RPC `-32601`.
   - `GET /api/mcp`: membalas `405 Method Not Allowed` (server tidak membuka stream SSE).
   - Negosiasi `protocolVersion` mendukung `"2025-06-18"`, `"2025-03-26"`, dan `"2024-11-05"`.
3. **Autentikasi:** Dilindungi `Authenticate::via::<ApiTokens>()` (`RequestGuard`) yang mencocokkan hash SHA-256 (`sha2 0.11`, `hex 0.4`) dari header `Authorization: Bearer`. Token query string tidak didukung. (Diperluas oleh [ADR-005](ADR-005-mcp-oauth.md) untuk mendukung penerbitan token Bearer via OAuth 2.1 + PKCE bagi web connector seperti Gemini Web.)

## Bukti

Hasil Spike C pada branch `spike/phase0` (`6f2ca60`), diuji dengan `curl` dan Python MCP SDK resmi `mcp==1.30.0` (`streamablehttp_client` + `ClientSession`) dari container terpisah di jaringan `second-brain-app-dev_default`:

```text
NO_TOKEN_STATUS=401
GET_MCP_STATUS=405
INITIALIZE_OK: 2025-06-18 name='second-brain-spike' title=None version='0.1.0' websiteUrl=None icons=None
LIST_TOOLS_OK: ['list_files_in_vault']
CALL_TOOL_OK: isError= False content= ['["README.md"]'] structured= {'result': ['README.md']}
```

## Konsekuensi

- Tidak ada server atau port HTTP terpisah untuk MCP; seluruh auth, rate limiting, logging, dan service vault menyatu dalam satu binary.
- Jika di masa depan ada tool yang butuh streaming progress, handler dapat mengembalikan `laravel::http::sse::EventStream` tanpa mengubah arsitektur route.
- Penambahan 23 tool di Fase 3 cukup mendaftarkan skema input JSON dan memanggil service `src/vault/` dan `src/actions/`.
