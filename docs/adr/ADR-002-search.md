# ADR-002: Search Bawaan Laravel Rust (Postgres + pgvector) dan Model Embedding Multilingual

## Status

Accepted (2026-12-12)

## Tanggal

2026-12-12

## Konteks

Sistem lama memakai `fastembed` (`BAAI/bge-small-en-v1.5`) + `sqlite-vec` + FTS5 + RRF kustom. Untuk proyek baru berbasis PostgreSQL + pgvector, kita menguji lewat Spike A dan Spike B pada branch `spike/phase0` (`6f2ca60`) apakah search bawaan `laravel-rust` (`#[model(searchable(embedding(dimensions = 384)))]` + `embed_with` + `.semantic()` / `.hybrid()`) serta `fastembed` Rust (`ParaphraseMLMiniLML12V2`) layak dipakai untuk catatan campuran Indonesia-Inggris.

Kebutuhan crate yang teridentifikasi saat spike:
- Feature `search` pada `laravel-rust` wajib diaktifkan (`features = ["database-postgres", "search"]`). `main` baru memakai `["database-postgres"]` dan akan menambahkan `"search"` di Fase 2.
- `fastembed 7.8.2` (`TextEmbedding::embed` membutuhkan `&mut self`, sehingga dibungkus `Arc<Mutex<Option<TextEmbedding>>>` dan dijalankan di `laravel::task::spawn_blocking`).

## Keputusan

1. **Menerima `EmbeddingModel::ParaphraseMLMiniLML12V2` (384 dimensi)** melalui `fastembed` lokal dan dipasang ke `app.search().embed_with(...)`.
2. **Menerima search bawaan framework di atas Postgres + pgvector**, dengan dua penyesuaian wajib di Fase 2:
   - **Cutoff `min_similarity`:** Default `database` engine (`0.4`) menyaring hasil yang relevan pada model multilingual (query `"belajar bahasa pemrograman"` menghasilkan 0 hit pada >= 0.4, tetapi ranking #1 pada `0.1`). Fase 2 perlu menyetel `min_similarity` lebih rendah (sekitar `0.15` sampai `0.25`) setelah evaluasi 20-30 query vault nyata.
   - **Parameter `weights` dan `alpha`:** `Search::weights(text, semantic)` menolak nilai `0.0`. Untuk tool `hybrid_search`, nilai `alpha == 0.0` harus diarahkan ke text search murni, `alpha == 1.0` ke `.semantic()`, dan `0.0 < alpha < 1.0` ke `.hybrid().weights(1.0 - alpha, alpha)`.
3. **Konfigurasi full-text PostgreSQL:** Log SQL membuktikan `SpikeDocument::search(...)` memanggil `to_tsvector('english', ...)` dan `plainto_tsquery('english', ...)`, sehingga index GIN dengan `.language("simple")` pada migrasi tidak dipakai oleh `#[search(full_text)]`. Di Fase 2, pilihannya adalah membuat index full-text default (`'english'`) agar terpakai oleh `Searchable`, atau memakai `db::search(...).language("simple")` langsung bila stemming bahasa Inggris mengganggu query bahasa Indonesia.

## Bukti

Hasil Spike A+B (`cargo run -- spike:search`, 8 dokumen uji Indonesia dan Inggris):

- Jumlah baris di `spike_documents` dengan `embedding IS NOT NULL`: `8`, `vector_dims(embedding)`: `384`.
- Latensi insert+embed per dokumen: dokumen pertama `52133 ms` (dev) / `51828 ms` (prod slim, termasuk unduh model + inisialisasi ONNX), dokumen ke-2 sampai ke-8: `16-21 ms` (dev) dan `12-15 ms` (prod slim).
- Latensi embed satu query: `5 ms` (dev) / `4 ms` (prod slim).

| Jenis query | Query | Top-3 hasil | Latensi |
|---|---|---|---|
| Text | `docker` | 1. Cara deploy Docker Compose ke server | 2 ms |
| Semantic (>= 0.4) | `memasak makanan` | 1. Resep nasi goreng kampung (1 hit) | 5 ms |
| Semantic (`min_similarity=0.1`) | `memasak makanan` | 1. Resep nasi goreng kampung, 2. Panduan menulis catatan harian, 3. Cara deploy Docker Compose ke server | 5 ms |
| Semantic (>= 0.4) | `how to cook rice` | 1. Resep nasi goreng kampung (1 hit) | 5 ms |
| Semantic (`min_similarity=0.1`) | `how to cook rice` | 1. Resep nasi goreng kampung, 2. Cara deploy Docker Compose ke server, 3. Catatan rapat proyek pentas lirik | 4 ms |
| Semantic (>= 0.4) | `belajar bahasa pemrograman` | (0 hit) | 5 ms |
| Semantic (`min_similarity=0.1`) | `belajar bahasa pemrograman` | 1. Belajar Rust ownership dan borrowing, 2. Panduan menulis catatan harian, 3. Catatan rapat proyek pentas lirik | 5 ms |
| Hybrid `weights=(0.5, 0.5)` | `deploy server` | 1. Cara deploy Docker Compose ke server | 6 ms |
| Hybrid `weights=(1.0, 0.0)` | `deploy server` | Error: `weights` takes positive weights | - |
| Hybrid `weights=(0.0, 1.0)` | `deploy server` | Error: `weights` takes positive weights | - |

Log SQL PostgreSQL (`postgres -c log_statement=all`):

```text
execute s23: create index "spike_documents_body_fulltext" on "spike_documents" using gin ((to_tsvector('simple', coalesce("body", ''))))
execute s12: ... (to_tsvector('english', coalesce("spike_documents"."body", ''))) @@ plainto_tsquery('english', $2) ...
```

## Konsekuensi

- Tidak perlu menulis ulang ~780 baris engine SQLite/FTS5/vec0/RRF secara manual.
- Query lintas bahasa (Inggris ke Indonesia) bekerja dengan latensi ~4-5 ms setelah model hangat.
- `Dockerfile` harus memakai base image Debian Trixie saat `fastembed` dipasang di `main` (Fase 2).
- Fase 2 wajib mengkalibrasi `min_similarity` dan memutuskan apakah full-text cukup memakai default `'english'` atau query kustom `'simple'`.
