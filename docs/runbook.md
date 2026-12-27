# Runbook Operasi & Cutover Produksi (`second-brain-app`)

Panduan ringkas untuk deploy produksi, konfigurasi SSH deploy key vault, bootstrap user/token, cron host harvester, cutover dari stack lama, serta backup/rollback PostgreSQL.

---

## 1. Prasyarat & Konfigurasi `.env` Produksi

Pastikan prasyarat berikut sudah siap di host:

- Docker Engine + Docker Compose v2 (`docker compose`).
- Jaringan Docker eksternal `cloudflare_net` sudah ada (`docker network inspect cloudflare_net`). Jika belum, buat dulu dengan `docker network create cloudflare_net`.
- Folder vault lokal (`second-brain`) sudah rapi (symlink `00_inbox` dan folder `scripts/` sudah dihapus).

Salin `.env.example` menjadi `.env` di direktori `second-brain-app`, lalu sesuaikan variabel produksi berikut (jangan pernah menaruh atau mencetak nilai rahasia asli ke git/log):

- `APP_ENV=production`
- `APP_DEBUG=false`
- `APP_URL=https://<domain-produksi-anda>`
- `APP_KEY=` - buat dengan perintah:
  ```bash
  docker compose run --rm app /app/second-brain-app key:generate --show
  ```
- `POSTGRES_DB=second_brain`
- `POSTGRES_USER=second_brain`
- `POSTGRES_PASSWORD=<password-kuat-postgres>`
- `DATABASE_URL=postgres://second_brain:<password-kuat-postgres>@postgres:5432/second_brain`
- `VAULTS_HOST_ROOT=/path/absolut/ke/vaults` (berisi subdirektori per vault, misal `personal/`, `kantor/`)
- `VAULTS_ROOT=/vaults` (`VAULT_PATH` tidak lagi dipakai di runtime; hanya fallback migrasi lama)
- `VAULT_SSH_DIR=/path/absolut/ke/vault-ssh` (dipakai oleh `docker-compose.prod.yml`)
- `GIT_AUTHOR_NAME="Second Brain"` dan `GIT_AUTHOR_EMAIL=<email-commit-anda>`
- `GIT_COMMITTER_NAME="${GIT_AUTHOR_NAME}"` dan `GIT_COMMITTER_EMAIL="${GIT_AUTHOR_EMAIL}"`
- `TELEGRAM_BOT_TOKEN=<token-bot-telegram>`
- `TELEGRAM_WEBHOOK_SECRET=<string-acak-rahasiakan>`
- `TELEGRAM_ALLOWED_CHAT_ID=<chat-id-telegram-anda>`
- *(Opsional OAuth 2.1 MCP)* `OAUTH_ALLOW_DCR=false`, `OAUTH_ACCESS_TOKEN_TTL_SECS=3600`, `OAUTH_REFRESH_TOKEN_TTL_SECS=2592000`, `OAUTH_AUTH_CODE_TTL_SECS=300`

Catatan domain & proxy:
- Karena `src/app.rs` mengaktifkan `trust_proxies(["*"])`, header `X-Forwarded-Proto: https` dari Cloudflare Tunnel menjaga URL metadata OAuth dan `WWW-Authenticate` tetap `https://`.
- Di host produksi, arahkan `SECOND_BRAIN_URL=https://<domain-produksi-anda>` pada env harvester agar cocok dengan proteksi `Host` header dari `APP_URL` (`host_harvester.py` sudah mengirim `User-Agent: second-brain-harvester/1.0` agar lolos Cloudflare Browser Integrity Check).

Pastikan `.env` memiliki permission terbatas (`chmod 600 .env`) dan tidak pernah di-commit ke git.

---

## 2. Setup SSH Deploy Key (Vault Git Push) & `docker-compose.prod.yml`

Sesuai ADR-004 dan D19, container `app`, `queue`, dan `scheduler` berjalan sebagai `appuser` (UID `1000`) dan memakai SSH deploy key khusus repo `MarcYovian/second-brain` (read-write) yang di-mount read-only ke `/home/appuser/.ssh`.

1. Buat direktori SSH khusus deploy key di host (misal di luar repo):
   ```bash
   mkdir -p /home/rodex/.ssh-second-brain-vault
   chmod 700 /home/rodex/.ssh-second-brain-vault
   ssh-keygen -t ed25519 -N "" -C "second-brain-app-deploy" -f /home/rodex/.ssh-second-brain-vault/id_ed25519
   ssh-keyscan -t ed25519 github.com > /home/rodex/.ssh-second-brain-vault/known_hosts
   chmod 600 /home/rodex/.ssh-second-brain-vault/id_ed25519
   chmod 644 /home/rodex/.ssh-second-brain-vault/id_ed25519.pub /home/rodex/.ssh-second-brain-vault/known_hosts
   ```
2. Buka repo GitHub `MarcYovian/second-brain` -> **Settings** -> **Deploy keys** -> **Add deploy key**:
   - Paste isi `id_ed25519.pub`.
   - Centang **Allow write access**.
3. Pastikan remote `origin` di masing-masing repo vault host memakai URL SSH:
   ```bash
   git -C /path/ke/vaults/personal remote set-url origin git@github.com:MarcYovian/second-brain.git
   ```
   Jika memakai lebih dari satu repo vault dengan deploy key berbeda, definisikan host alias di `config` dalam `VAULT_SSH_DIR` (misal `Host github-kantor`) lalu arahkan remote vault tersebut ke `git@github-kantor:org/vault-kantor.git`.
4. Set `VAULT_SSH_DIR=/home/rodex/.ssh-second-brain-vault` di `.env`, lalu cek konfigurasi compose:
   ```bash
   docker compose -f docker-compose.yml -f docker-compose.prod.yml config -q
   ```

---

## 3. Bootstrap Awal

1. Build dan jalankan seluruh stack produksi:
   ```bash
   docker compose -f docker-compose.yml -f docker-compose.prod.yml up -d --build
   ```
2. Verifikasi health endpoint dan status container:
   ```bash
   docker compose -f docker-compose.yml -f docker-compose.prod.yml ps
   curl -fsS http://127.0.0.1:8098/up
   ```
3. Uji akses SSH Git dari dalam container `app` sebelum mengaktifkan sinkronisasi harian:
   ```bash
   docker compose -f docker-compose.yml -f docker-compose.prod.yml exec -T app git -C /vaults/personal ls-remote origin
   ```
4. Buat akun user tunggal (tidak ada halaman registrasi publik):
   ```bash
   docker compose -f docker-compose.yml -f docker-compose.prod.yml exec -T app \
     /app/second-brain-app user:create --email "<email-anda>" --name "<nama-anda>" --password "<password-kuat>"
   ```
5. Daftarkan vault yang sudah ada (`vault:adopt`) atau buat vault baru (`vault:create`), lalu verifikasi dengan `vault:list`:
   ```bash
   # Mengadopsi folder vault existing di /vaults/personal tanpa menulis file apa pun:
   docker compose -f docker-compose.yml -f docker-compose.prod.yml exec -T app \
     /app/second-brain-app vault:adopt --slug personal --path personal --name "Personal" --kind personal --default --notify-telegram

   # Membuat vault baru (scaffold template PARA + git init + index awal):
   docker compose -f docker-compose.yml -f docker-compose.prod.yml exec -T app \
     /app/second-brain-app vault:create --name "Kantor" --slug kantor --kind work

   # Cek daftar seluruh vault terdaftar:
   docker compose -f docker-compose.yml -f docker-compose.prod.yml exec -T app \
     /app/second-brain-app vault:list
   ```
6. Buat API token terpisah sesuai ability (`mcp`, `capture`, `harvest`) dan wajib mengikat `--vault <slug>` (bisa diulang atau dipisah koma). Simpan token yang dicetak karena hanya muncul sekali:
   ```bash
   docker compose -f docker-compose.yml -f docker-compose.prod.yml exec -T app \
     /app/second-brain-app token:create --email "<email-anda>" --name "mcp-personal" --abilities "mcp" --vault personal

   docker compose -f docker-compose.yml -f docker-compose.prod.yml exec -T app \
     /app/second-brain-app token:create --email "<email-anda>" --name "mcp-kantor" --abilities "mcp" --vault kantor

   docker compose -f docker-compose.yml -f docker-compose.prod.yml exec -T app \
     /app/second-brain-app token:create --email "<email-anda>" --name "capture-clipper" --abilities "capture" --vault personal

   docker compose -f docker-compose.yml -f docker-compose.prod.yml exec -T app \
     /app/second-brain-app token:create --email "<email-anda>" --name "host-harvester" --abilities "harvest" --vault personal
   ```
7. Bangun index penuh seluruh vault aktif (atau satu vault dengan `--vault <slug>`) ke PostgreSQL + pgvector:
   ```bash
   docker compose -f docker-compose.yml -f docker-compose.prod.yml exec -T app \
     /app/second-brain-app vault:index --force
   ```

---

## 4. Setup Cron di Host untuk `scripts/host_harvester.py`

Script `scripts/host_harvester.py` hanya memakai stdlib Python 3 (tanpa virtualenv/pip).

1. Uji dry-run di host terlebih dahulu:
   ```bash
   python3 /path/ke/second-brain-app/scripts/host_harvester.py \
     --dry-run \
     --repos "/path/ke/repo1,/path/ke/repo2"
   ```
2. Simpan token `harvest` di file environment khusus host dengan permission ketat (misal `/home/rodex/.config/second-brain-harvester.env`, `chmod 600`):
   ```ini
   SECOND_BRAIN_URL=https://<domain-produksi-anda>
   SECOND_BRAIN_HARVEST_TOKEN=<token-ability-harvest>
   HARVEST_REPOS=/path/ke/repo1,/path/ke/repo2
   HARVEST_AUTHOR=<nama-atau-email-git-opsional>
   ```
3. Tambahkan jadwal di `crontab -e` (misalnya pukul 22:55 WIB setiap hari, sebelum `vault:sync` otomatis pukul 23:00 WIB):
   ```cron
   55 22 * * * set -a; . /home/rodex/.config/second-brain-harvester.env; set +a && /usr/bin/python3 /path/ke/second-brain-app/scripts/host_harvester.py >> /home/rodex/.local/log/second-brain-harvester.log 2>&1
   ```

---

## 5. Checklist Cutover

Jalankan urutan ini saat siap berpindah dari stack lama ke `second-brain-app`:

- [ ] **Push cleanup vault**: review commit lokal di repo vault (`git log -n 3` dan `git status`), lalu `git push origin main`.
- [ ] **Arahkan Cloudflare Tunnel**: ubah target service di konfigurasi Cloudflare Tunnel menjadi `http://second_brain_app:8000` (berada di jaringan `cloudflare_net`).
- [ ] **Update AI clients (MCP)**: arahkan URL server MCP per vault ke `https://<domain-produksi-anda>/api/v/<slug>/mcp` dengan header `Authorization: Bearer <token-vault-terkait>` (tanpa query string token, transport Streamable HTTP). Endpoint lama `/api/mcp` tetap tersedia sebagai alias kompatibilitas untuk token yang memiliki tepat 1 grant vault aktif.
- [ ] **Update Telegram Webhook**: daftarkan ulang webhook bot ke `https://<domain-produksi-anda>/api/v1/webhooks/telegram` dengan parameter `secret_token` sama persis seperti `TELEGRAM_WEBHOOK_SECRET` di `.env`:
  ```bash
  curl -fsS -X POST "https://api.telegram.org/bot<TELEGRAM_BOT_TOKEN>/setWebhook" \
    -d "url=https://<domain-produksi-anda>/api/v1/webhooks/telegram" \
    -d "secret_token=<TELEGRAM_WEBHOOK_SECRET>"
  ```
- [ ] **Verifikasi end-to-end**: buka UI web, tes `/api/mcp` (`tools/list`), kirim capture uji, dan cek halaman `/automations`.
- [ ] **Rotasi token lama**: cabut/hapus seluruh API token dan secret lama yang dipakai stack lama.
- [ ] **Matikan stack lama**: hentikan service/container `second-brain-mcp` dan `second-brain-web`, lalu nonaktifkan cron harvester lama.
- [ ] **Arsipkan repo lama**: setelah stabil, arsipkan repositori `second-brain-mcp` dan `second-brain-web` di GitHub (Read-only Archive).

---

## 6. Backup/Restore PostgreSQL & Rollback

### Backup PostgreSQL

```bash
mkdir -p /home/rodex/backups/second-brain
docker compose -f docker-compose.yml -f docker-compose.prod.yml exec -T postgres \
  pg_dump -U second_brain -d second_brain -Fc > "/home/rodex/backups/second-brain/sb-$(date +%F).dump"
```

### Restore PostgreSQL

```bash
docker compose -f docker-compose.yml -f docker-compose.prod.yml stop app queue scheduler watcher
docker compose -f docker-compose.yml -f docker-compose.prod.yml exec -T postgres \
  pg_restore -U second_brain -d second_brain --clean --if-exists < "/home/rodex/backups/second-brain/sb-YYYY-MM-DD.dump"
docker compose -f docker-compose.yml -f docker-compose.prod.yml up -d
```

Catatan: file Markdown di vault tetap sumber kebenaran. Jika hanya index pencarian/task yang bermasalah, cukup jalankan `vault:index --force` (atau `vault:index --force --vault <slug>`) tanpa restore DB.

### Backup & Arsip Multi-Vault

1. **Backup per vault di host** (selain push git harian):
   ```bash
   tar -czf "/home/rodex/backups/second-brain/vault-personal-$(date +%F).tar.gz" -C "${VAULTS_HOST_ROOT}" personal
   ```
2. **Arsip vault** (menonaktifkan akses web/API/MCP/scheduler/watcher tanpa menghapus folder disk maupun histori DB):
   ```bash
   docker compose -f docker-compose.yml -f docker-compose.prod.yml exec -T app \
     /app/second-brain-app vault:archive --slug kantor
   ```
   Catatan: CLI dan UI menolak pengarsipan vault yang berstatus `is_default` atau vault aktif terakhir. Pindahkan default terlebih dahulu lewat `/vaults` sebelum mengarsipkan vault lama.
3. **Watcher dinamis**: container `watcher` (`vault:watch`) memantau semua vault aktif di `VAULTS_ROOT` dan menyegarkan daftar vault setiap 60 detik, sehingga `vault:create`, `vault:adopt`, dan `vault:archive` otomatis aktif tanpa restart container.

### Rollback Cepat

1. Arahkan kembali Cloudflare Tunnel ke upstream stack lama.
2. Kembalikan webhook Telegram ke endpoint stack lama (jika sebelumnya sudah dipindahkan).
3. Jalankan kembali container/service stack lama dan hentikan stack baru sementara (`docker compose -f docker-compose.yml -f docker-compose.prod.yml stop app queue scheduler watcher`) sambil mempertahankan data vault dan dump PostgreSQL untuk investigasi.

---

## 7. Alur CI/CD & Auto-Deploy (`main` -> `production`)

Repositori GitHub `MarcYovian/second-brain-app` menerapkan dua branch terproteksi:

- **`main`** *(default branch)*: seluruh perubahan/PR fitur masuk ke sini dulu. Wajib lewat Pull Request dan lolos 5 check CI (`Rust`, `Frontend`, `Python`, `Security`, `E2E`).
- **`production`**: branch produksi. Hanya menerima Pull Request dari `main` (dijaga oleh job `PR Branch Guard` dan `Docker Build Check`) dan wajib lolos 6 check CI sebelum merge.

Setiap merge/push ke `production` otomatis menjalankan workflow `.github/workflows/deploy.yml`:
1. Build image Docker `prod` (`linux/amd64`) lalu push ke GHCR (`ghcr.io/marcyovian/second-brain-app:sha-<7>` dan `:latest`).
2. Koneksi ke Tailscale homelab lalu deploy via SSH (`git checkout/merge production`, `docker compose pull`, `migrate --force`, `up -d --no-build`, dan cek `/up`).

### GitHub Environment Secrets (`production`)

Siapkan environment `production` di GitHub repo Settings -> Environments -> `production` dengan 6 secrets berikut:

- `TS_OAUTH_CLIENT_ID` (OAuth client ID Tailscale dengan tag `tag:ci`)
- `TS_OAUTH_SECRET` (OAuth secret Tailscale)
- `HOMELAB_HOST` (hostname atau IP Tailscale homeserver)
- `HOMELAB_USER` (username SSH di homeserver)
- `HOMELAB_SSH_KEY` (private key SSH untuk login ke homeserver)
- `HOMELAB_APP_DIR` (path absolut repo `second-brain-app` di homeserver, misal `/opt/second-brain/second-brain-app`)

---

## 8. Menghubungkan Gemini Web / Claude Web via OAuth 2.1 MCP

Endpoint `POST /api/v/<slug>/mcp` (dan alias single-grant `POST /api/mcp`) mendukung **OAuth 2.1 + PKCE (S256)** sesuai spesifikasi MCP (RFC 9728 + RFC 8414 + RFC 8707) di samping Static Bearer Token (`/api-tokens`).

1. Di dialog **Terhubung ke server MCP** pada Gemini Web, klik **Salin URI pengalihan** (format: `https://oauth-redirect.googleusercontent.com/r/...`).
2. Buka halaman **Integrations & MCP** (`/integrations`) di web Second Brain.
3. Pada bagian **OAuth 2.1 MCP Clients**, isi **Client Name** (misal `Gemini Web`) dan tempel **Redirect URI** tersebut, lalu klik **Register OAuth Client**.
4. Salin **Client ID** dan **Client Secret** yang muncul sekali di banner.
5. Kembali ke dialog Gemini Web, masukkan:
   - **URL Server MCP:** `https://<domain-produksi-anda>/api/v/<slug>/mcp` (misal `/api/v/personal/mcp`)
   - **Client ID** dan **Rahasia klien** dari langkah 4
6. Klik **Berikutnya**, login ke Second Brain jika diminta, lalu klik **Allow Access** pada halaman konfirmasi OAuth.
7. Opsional: atur `OAUTH_ALLOW_DCR=true` di `.env` jika ingin mengizinkan Dynamic Client Registration (RFC 7591) untuk client yang membutuhkannya. Default-nya `false`.

### Subdomain MCP per Vault (Gemini Web & Cloudflare Tunnel)

Karena Gemini Web membatasi maksimal 1 custom MCP connector per origin/host, gunakan `VAULT_HOST_SUFFIX` (lihat [ADR-007](adr/ADR-007-vault-host-subdomains.md)) agar setiap vault memiliki origin unik (misalnya `https://<slug>-brain.example.com/api/mcp`) sementara Web UI tetap di `https://brain.example.com`:

1. Set di `.env` server production:
   ```ini
   APP_URL=https://brain.example.com
   VAULT_HOST_SUFFIX=-brain.example.com
   ```
   Recreate container `app`: `docker compose -f docker-compose.yml -f docker-compose.prod.yml up -d --no-build --force-recreate app`.
2. Di Cloudflare Tunnel yang melayani `brain.example.com`, pilih salah satu:
   - **Wildcard 1x setup (otomatis untuk semua vault baru):** tambah Public Hostname `*.example.com` di urutan paling bawah (setelah semua service spesifik lain) mengarah ke service `second-brain-app`, plus CNAME DNS `*` (proxied). Subdomain liar otomatis ditolak `404` oleh `RejectUnknownVaultHost`.
   - **Eksplisit per vault:** tambah Public Hostname + CNAME proxied `<slug>-brain.example.com` untuk masing-masing vault aktif.
3. Buat **OAuth Client terpisah per vault** di halaman `/integrations` (agar pencabutan akses satu vault tidak memutus vault lain), lalu hubungkan `https://<slug>-brain.example.com/api/mcp` di masing-masing konektor Gemini Web.
4. Override hostname kustom per vault (opsional): gunakan `--host custom.example.com` pada `vault:create`/`vault:adopt` atau isi **Custom MCP Hostname** di `/vaults`.

---

## 9. Pemeliharaan Index & Retensi Audit MCP

- **Jaring Pengaman Index (`vault:index`):** Scheduler menjalankan `vault:index` setiap 6 jam (UTC) dengan `.without_overlapping()`. File yang `content_hash`-nya tidak berubah otomatis dilewati.
- **Re-index Setelah Upgrade Breadcrumb:** Setelah rilis yang memperkaya format `breadcrumb` chunk (title, folder, tags), jalankan re-index paksa sekali agar embedding lama diperbarui:
  ```bash
  docker compose exec app laravel vault:index --force
  ```
- **Retensi Audit Log (`audit:prune`):** Scheduler menjalankan `audit:prune` setiap hari pukul `02:00` UTC untuk menghapus baris `mcp_audit_logs` yang lebih tua dari 30 hari. Bisa juga dijalankan manual dengan jendela hari kustom:
  ```bash
  docker compose exec app laravel audit:prune --days 30
  ```

