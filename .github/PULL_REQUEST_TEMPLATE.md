## Ringkasan Perubahan
-

## Aturan Branching
- [ ] PR dari branch fitur ditujukan ke `main` (bukan langsung ke `production`).
- [ ] Jika ini PR promosi rilis ke `production`, branch asal adalah `main` dan semua check di `main` sudah hijau.

## Checklist Verifikasi Lokal
- [ ] Rust: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`
- [ ] Frontend: `npm run types:check`, `npm run check`, `npm run build`
- [ ] Python / E2E (jika relevan): `python3 -m unittest discover -s scripts -p "test_*.py" -v`
- [ ] Tidak ada secret, token, atau `.env` yang ikut ter-commit.
