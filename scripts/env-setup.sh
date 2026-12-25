#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

if ! command -v docker >/dev/null 2>&1; then
    echo "Error: docker is not installed or not on PATH." >&2
    exit 1
fi

if ! docker compose version >/dev/null 2>&1; then
    echo "Error: docker compose plugin is not available." >&2
    exit 1
fi

if [ ! -f .env ]; then
    cp .env.example .env
    chmod 600 .env
fi

DEV_UID="$(id -u)"
DEV_GID="$(id -g)"

DEV_UID="$DEV_UID" DEV_GID="$DEV_GID" python3 - <<'PY'
import os
from pathlib import Path

env_path = Path(".env")
updates = {
    "DEV_UID": os.environ["DEV_UID"],
    "DEV_GID": os.environ["DEV_GID"],
}

lines = env_path.read_text(encoding="utf-8").splitlines()
seen = set()
out = []
for line in lines:
    matched = False
    for key, value in updates.items():
        if line.startswith(f"{key}="):
            out.append(f"{key}={value}")
            seen.add(key)
            matched = True
            break
    if not matched:
        out.append(line)

for key, value in updates.items():
    if key not in seen:
        out.append(f"{key}={value}")

env_path.write_text("\n".join(out) + "\n", encoding="utf-8")
PY
chmod 600 .env

VAULTS_HOST_ROOT="$(python3 - <<'PY'
from pathlib import Path

value = "./vaults"
for raw_line in Path(".env").read_text(encoding="utf-8").splitlines():
    if raw_line.startswith("VAULTS_HOST_ROOT="):
        candidate = raw_line.split("=", 1)[1].strip()
        if len(candidate) >= 2 and candidate[0] == candidate[-1] and candidate[0] in ("'", '"'):
            candidate = candidate[1:-1]
        if candidate:
            value = candidate
        break
print(value)
PY
)"

mkdir -p "$VAULTS_HOST_ROOT" storage/app storage/logs

extra_ca_file=""
cleanup() {
    if [ -n "$extra_ca_file" ] && [ -f "$extra_ca_file" ]; then
        rm -f "$extra_ca_file"
    fi
}
trap cleanup EXIT

if [ -d /usr/local/share/ca-certificates ]; then
    shopt -s nullglob
    ca_certs=(/usr/local/share/ca-certificates/*.crt)
    shopt -u nullglob
    if [ "${#ca_certs[@]}" -gt 0 ]; then
        extra_ca_file="$(mktemp)"
        cat "${ca_certs[@]}" > "$extra_ca_file"
    fi
fi

if [ -n "$extra_ca_file" ]; then
    docker build \
        --target dev \
        --secret "id=extra_ca_cert,src=${extra_ca_file}" \
        -t second-brain-app:dev \
        .
else
    docker compose -f docker-compose.dev.yml build app
fi
docker compose -f docker-compose.dev.yml up -d --wait postgres
docker compose -f docker-compose.dev.yml up init_volumes

docker compose -f docker-compose.dev.yml run --rm -T app sh -c \
    'mkdir -p /tmp/home && npm ci && cargo build --bin second-brain-app && npm run build'

if ! grep -qE '^APP_KEY=[^[:space:]"'\'']+' .env; then
    echo "Generating APP_KEY in .env..."
    docker compose -f docker-compose.dev.yml run --rm --no-deps -T app \
        ./target/debug/second-brain-app key:generate --show \
        | tr -d '\r' \
        | grep -E '^base64:' \
        | tail -n 1 \
        | python3 -c '
import sys
from pathlib import Path

key = sys.stdin.read().strip()
if not key.startswith("base64:"):
    raise SystemExit("Error: generated APP_KEY does not start with base64:.")

env_path = Path(".env")
lines = env_path.read_text(encoding="utf-8").splitlines()
out = []
replaced = False
for line in lines:
    if line.startswith("APP_KEY="):
        out.append(f"APP_KEY={key}")
        replaced = True
    else:
        out.append(line)
if not replaced:
    out.append(f"APP_KEY={key}")
env_path.write_text("\n".join(out) + "\n", encoding="utf-8")
'
    chmod 600 .env
fi

docker compose -f docker-compose.dev.yml run --rm -T app ./target/debug/second-brain-app migrate --force

echo "Environment setup completed successfully."
