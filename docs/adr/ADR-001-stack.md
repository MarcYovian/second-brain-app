# ADR-001: Stack Laravel Rust 0.3.0, PostgreSQL + pgvector, dan Topologi Docker Compose

## Status

Accepted (2026-12-12)

## Tanggal

2026-12-12

## Konteks

Sistem Second Brain lama terpecah menjadi `second-brain-mcp` (Python + SQLite/sqlite-vec) dan `second-brain-web` (React + Nginx). Proyek baru `second-brain-app` menggabungkan backend, MCP, scheduler, queue, dan UI dalam satu repo berbasis Laravel Rust, sementara repo vault `second-brain` tetap terpisah sebagai penyimpan file Markdown.

Selama analisis dokumentasi resmi `laravel-rust 0.3.0` dan persiapan Fase 0 ditemukan tiga hal penting:

1. Engine search bawaan framework (`SEARCH_ENGINE=database`) hanya mendukung kolom vektor di PostgreSQL (`pgvector`) dan MariaDB 11.7+, tidak di SQLite.
2. Di server sudah berjalan stack `crypto-rust` dengan PostgreSQL sendiri, sehingga database Second Brain harus diisolasi penuh (container, volume, jaringan, dan kredensial terpisah).
3. Di host sudah tersedia jaringan eksternal Docker `cloudflare_net` untuk tunnel.

## Keputusan

1. **Framework:** Menggunakan `laravel-rust = "0.3"` (terpasang `0.3.0`, Rust 1.100.1, Edition 2024) dan mengikuti struktur, konvensi handler, model, migrasi, queue, scheduler, serta frontend Inertia v3 + React 19 + Tailwind v4 sesuai standar resmi (`docs/laravel-rust-0.3.0/`).
2. **Database:** Menggunakan PostgreSQL 17 + pgvector (`pgvector/pgvector:pg17`) pada container `second_brain_postgres` dengan volume `postgres_data` dan jaringan `second_brain_net` sendiri.
3. **Topologi Compose (`docker-compose.yml`):** Satu image produksi (`second-brain-app:prod`, target `prod` di `Dockerfile`) menjalankan `migrate` (sekali jalan), `app` (`127.0.0.1:8098`), `queue` (`queue:work`), dan `scheduler` (`schedule:work`). Container `app` terhubung ke `second_brain_net` dan jaringan eksternal `cloudflare_net`. Layanan `watcher` (`vault:watch`) ditambahkan di Fase 1.
4. **Toolchain dalam Docker:** Host tidak memiliki `cargo` atau `php`, sehingga seluruh build, migrasi, lint, dan test dijalankan di container `dev`.
5. **Temuan dev workflow dan base image:**
   - Container `dev` saat ini berjalan sebagai `root`, sehingga file yang dibuat di dalamnya (misal `make:migration`, `cargo add`, `public/build`, `storage/app/fastembed`) menjadi milik `root` di host. Tindak lanjut Fase 1: tambahkan `user: "1000:1000"` dan volume `cargo`/`target` yang writable pada `docker-compose.dev.yml`.
   - Pada `spike/phase0`, `fastembed`/`ort-sys` gagal link di Debian Bookworm karena simbol glibc >= 2.38 (`__isoc23_strtoll`), lalu berhasil setelah base image diganti ke `rust:1.100-trixie` dan `debian:trixie-slim` (`libssl3t64`). Perubahan `trixie` pada `main` akan diterapkan di Fase 2 saat `fastembed` masuk ke `main`.
   - Em-dash bawaan starter di `AGENTS.md` diganti dengan `:` untuk memenuhi aturan proyek bebas em/en-dash.

## Bukti

Setup produksi pada `main` (`6b59622`):

```text
NAME                     STATUS
second_brain_app         Up 20 seconds (healthy)
second_brain_migrate     Exited (0) 21 seconds ago
second_brain_postgres    Up 27 seconds (healthy)
second_brain_queue       Up 20 seconds
second_brain_scheduler   Up 20 seconds
--- /up --- HTTP 200
--- / --- HTTP 200
--- ldd --- LDD_OK_NO_MISSING
```

Quality gate pada `main`:

```text
cargo fmt --check                          -> exit 0
cargo clippy --all-targets -- -D warnings  -> exit 0
cargo test                                 -> 2 passed; 0 failed (tests/api.rs, tests/welcome.rs)
npm run types:check                        -> exit 0
npm run check                              -> 15 files formatted, 0 warnings/errors
npm run build                              -> built in 460ms
```

## Konsekuensi

- Satu repo aplikasi menghasilkan satu binary dan satu image Docker untuk seluruh proses.
- Isolasi data, kredensial, dan resource dari `crypto-rust` terjaga penuh.
- Upgrade `laravel-rust` harus meninjau `docs/laravel-rust-0.3.0/upgrade.md` karena versi 0.3 masih muda.
- Fase 1 perlu membereskan kepemilikan user di `docker-compose.dev.yml` (`1000:1000`), dan Fase 2 perlu meng-upgrade base image `Dockerfile` di `main` ke `trixie`.
