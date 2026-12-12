# ADR-004: Bind Mount Vault dan Sinkronisasi Git dari Container

## Status

Accepted (2026-12-12)

## Tanggal

2026-12-12

## Konteks

Vault `second-brain` tetap berada di host sebagai folder Markdown + `.git` agar dapat dibuka langsung oleh Obsidian desktop maupun disunting dari container Docker (`second-brain-app`). Aplikasi produksi berjalan sebagai user `appuser` (UID `1000`) di dalam image `debian:trixie-slim`, dan harus bisa menulis catatan baru ke bind mount `/vault`, melakukan `git commit`, dan `git push` sekali sehari pukul 23:00 WIB tanpa merusak kepemilikan file di host atau memicu error `dubious ownership` dari Git.

## Keputusan

1. **Menyamakan UID container produksi dengan pemilik vault di host (`1000:1000`).** Image `prod` memakai user `appuser` (UID 1000) dan menyertakan paket `git` dan `openssh-client`.
2. **Menjalankan operasi Git melalui `laravel::process::Process`** dengan argumen array langsung (tanpa shell), working directory `/vault`, dan `.ensure_successful()?` serta file lock bersama saat sinkronisasi.
3. **Autentikasi push ke GitHub pada fase implementasi:** Memakai SSH deploy key khusus repo `MarcYovian/second-brain` (read-write) yang di-mount read-only ke `/home/appuser/.ssh/id_ed25519` bersama `known_hosts` dan variabel lingkungan `GIT_SSH_COMMAND`. Pembuatan dan pemasangan deploy key di GitHub akan dilakukan pemilik pada fase selanjutnya sebelum cutover.

## Bukti

Hasil Spike D pada branch `spike/phase0` (`6f2ca60`) menggunakan image `second-brain-app:spike` (target `prod`, `debian:trixie-slim`, user `appuser` UID 1000) terhadap bare remote `/tmp/sb-spike/remote.git` dan bind mount `/tmp/sb-spike/vault:/vault`:

```text
HOST_UID=1000 HOST_GID=1000
=== ldd check in prod spike image ===
LDD_OK
=== spike:git in prod spike image ===
Wrote /vault/00_raw/inbox/spike-1797080880.md
Committed and pushed vault spike note.
=== remote.git last commit ===
c126355 vault: spike commit Marcellinus Yovian <marcellinusyovian@gmail.com>
=== host file ownership ===
-rw-r--r-- 1 rodex rodex 51 Dec 12 20:08 spike-1797080880.md
```

Selain itu, `spike:search` juga berhasil dijalankan langsung di image `prod` slim yang sama (`12-15 ms` per dokumen untuk dokumen 2-8, `4 ms` per query, 384 dimensi), membuktikan `fastembed` dan ONNX Runtime berjalan tanpa dependensi build di runtime produksi.

## Konsekuensi

- Tidak terjadi error `dubious ownership` karena UID host dan UID `appuser` sama-sama `1000`.
- File yang ditulis dari container langsung dimiliki user `rodex` di host, sehingga Obsidian desktop maupun cron host tidak terhambat permission.
- Pada Fase 1/5 perlu menyiapkan mounting SSH deploy key + `known_hosts` dan `flock` sebelum `vault:sync` diaktifkan ke GitHub sungguhan.
