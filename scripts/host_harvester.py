#!/usr/bin/env python3
"""Host git activity harvester for Second Brain (/api/v1/daily-harvests).

Stdlib-only Python 3 script designed to run on the host via cron.
Scans local git repositories for commits on a target date and submits them
as JSON items to the Second Brain daily-harvests API endpoint.
"""

from __future__ import annotations

import argparse
import datetime
import json
import os
import pathlib
import subprocess
import sys
import urllib.error
import urllib.request


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Harvest local git commits for a date and POST to Second Brain.",
    )
    parser.add_argument(
        "--date",
        default=datetime.date.today().isoformat(),
        help="Target commit date in YYYY-MM-DD format (default: today).",
    )
    parser.add_argument(
        "--repos",
        action="append",
        default=[],
        help="Comma-separated local git repository paths (fallback: HARVEST_REPOS).",
    )
    parser.add_argument(
        "--author",
        default=None,
        help="Optional git author filter (fallback: HARVEST_AUTHOR).",
    )
    parser.add_argument(
        "--url",
        default=None,
        help="Second Brain base URL (fallback: SECOND_BRAIN_URL).",
    )
    parser.add_argument(
        "--token-env",
        default="SECOND_BRAIN_HARVEST_TOKEN",
        help="Environment variable name holding the Bearer token (default: SECOND_BRAIN_HARVEST_TOKEN).",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="Print formatted JSON payload to stdout without making an HTTP call.",
    )
    return parser.parse_args(argv)


def resolve_repo_paths(cli_repos: list[str]) -> list[pathlib.Path]:
    raw_entries: list[str] = []
    if cli_repos:
        raw_entries.extend(cli_repos)
    else:
        env_repos = os.environ.get("HARVEST_REPOS", "").strip()
        if env_repos:
            raw_entries.append(env_repos)

    seen: set[pathlib.Path] = set()
    resolved: list[pathlib.Path] = []
    for entry in raw_entries:
        for part in entry.split(","):
            candidate = part.strip()
            if not candidate:
                continue
            path = pathlib.Path(candidate).expanduser().resolve()
            if path not in seen:
                seen.add(path)
                resolved.append(path)
    return resolved


def collect_repo_commits(
    repo_path: pathlib.Path,
    target_date: datetime.date,
    author: str | None,
) -> list[dict[str, str]]:
    if not repo_path.is_dir():
        print(f"[warn] Skipping missing directory: {repo_path}", file=sys.stderr)
        return []

    date_str = target_date.isoformat()
    cmd = [
        "git",
        "-C",
        str(repo_path),
        "log",
        f"--since={date_str} 00:00:00",
        f"--until={date_str} 23:59:59",
        "--format=%H%x1f%h%x1f%s",
    ]
    if author:
        cmd.append(f"--author={author}")

    proc = subprocess.run(cmd, capture_output=True, text=True, check=False)
    if proc.returncode != 0:
        detail = proc.stderr.strip() or proc.stdout.strip() or f"exit code {proc.returncode}"
        print(f"[warn] Git log failed in {repo_path}: {detail}", file=sys.stderr)
        return []

    repo_name = repo_path.name
    items: list[dict[str, str]] = []
    seen_hashes: set[str] = set()
    for line in proc.stdout.splitlines():
        if not line.strip():
            continue
        parts = line.split("\x1f", 2)
        if len(parts) != 3:
            continue
        full_hash, short_hash, subject = (p.strip() for p in parts)
        if not full_hash or full_hash in seen_hashes:
            continue
        seen_hashes.add(full_hash)
        items.append(
            {
                "source": f"git:{repo_name}",
                "text": f"{subject} ({short_hash})",
                "ref": full_hash,
            }
        )
    return items


def post_harvest(base_url: str, token: str, payload: dict[str, object]) -> tuple[int, str]:
    endpoint = f"{base_url.rstrip('/')}/api/v1/daily-harvests"
    body = json.dumps(payload).encode("utf-8")
    req = urllib.request.Request(
        endpoint,
        data=body,
        method="POST",
        headers={
            "Authorization": f"Bearer {token}",
            "Content-Type": "application/json",
            "Accept": "application/json",
            "User-Agent": "second-brain-harvester/1.0",
        },
    )
    with urllib.request.urlopen(req, timeout=30) as resp:
        return resp.status, resp.read().decode("utf-8", errors="replace")


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)

    try:
        target_date = datetime.date.fromisoformat(args.date.strip())
    except ValueError:
        print(f"[error] Invalid --date '{args.date}': expected YYYY-MM-DD.", file=sys.stderr)
        return 2

    repo_paths = resolve_repo_paths(args.repos)
    if not repo_paths:
        print("[error] No repositories specified. Pass --repos or set HARVEST_REPOS.", file=sys.stderr)
        return 2

    author = args.author if args.author is not None else os.environ.get("HARVEST_AUTHOR", "").strip()
    author = author or None

    items: list[dict[str, str]] = []
    for repo_path in repo_paths:
        items.extend(collect_repo_commits(repo_path, target_date, author))

    payload: dict[str, object] = {
        "date": target_date.isoformat(),
        "items": items,
    }

    if args.dry_run:
        print(json.dumps(payload, indent=2, ensure_ascii=False))
        return 0

    if not items:
        print(f"No commits found for {target_date.isoformat()}; skipping POST.")
        return 0

    base_url = (args.url if args.url is not None else os.environ.get("SECOND_BRAIN_URL", "")).strip()
    if not base_url:
        print("[error] Missing Second Brain URL. Pass --url or set SECOND_BRAIN_URL.", file=sys.stderr)
        return 2

    token = os.environ.get(args.token_env, "").strip()
    if not token:
        print(f"[error] Missing bearer token in environment variable {args.token_env}.", file=sys.stderr)
        return 2

    try:
        status, response_body = post_harvest(base_url, token, payload)
    except urllib.error.HTTPError as err:
        detail = err.read().decode("utf-8", errors="replace")
        print(f"[error] HTTP {err.code} from daily-harvests API: {detail}", file=sys.stderr)
        return 1
    except urllib.error.URLError as err:
        print(f"[error] Failed to reach daily-harvests API: {err.reason}", file=sys.stderr)
        return 1

    print(f"Posted {len(items)} item(s) for {target_date.isoformat()} (HTTP {status}): {response_body}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
