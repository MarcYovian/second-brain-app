## Ringkasan Perubahan
-

## Aturan Branching
- [ ] PR dari branch fitur ditujukan ke `development` (bukan langsung ke `main`).
- [ ] Jika ini PR promosi rilis ke `main`, branch asal adalah `development` dan semua check di `development` sudah hijau.

## Checklist Verifikasi Lokal
- [ ] Rust: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`
- [ ] Frontend: `npm run types:check`, `npm run check`, `npm run build`
- [ ] Python / E2E (jika relevan): `python3 -m unittest discover -s scripts -p "test_*.py" -v`
- [ ] Tidak ada secret, token, atau `.env` yang ikut ter-commit.
