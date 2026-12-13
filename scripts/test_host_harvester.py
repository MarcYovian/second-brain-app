#!/usr/bin/env python3
"""Unit tests for scripts/host_harvester.py (stdlib unittest only)."""

from __future__ import annotations

import contextlib
import datetime
import io
import json
import os
import pathlib
import subprocess
import sys
import tempfile
import unittest
import urllib.error
from unittest import mock

SCRIPTS_DIR = pathlib.Path(__file__).resolve().parent
if str(SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPTS_DIR))

import host_harvester  # noqa: E402


def _run_git(repo: pathlib.Path, args: list[str], env: dict[str, str] | None = None) -> subprocess.CompletedProcess[str]:
    merged_env = os.environ.copy()
    if env:
        merged_env.update(env)
    proc = subprocess.run(
        ["git", "-C", str(repo), *args],
        capture_output=True,
        text=True,
        env=merged_env,
        check=False,
    )
    if proc.returncode != 0:
        raise AssertionError(f"git {args} failed: {proc.stderr or proc.stdout}")
    return proc


def _init_repo_with_commits(repo: pathlib.Path) -> dict[str, str]:
    subprocess.run(["git", "init", str(repo)], capture_output=True, text=True, check=True)
    _run_git(repo, ["config", "user.name", "Alice Developer"])
    _run_git(repo, ["config", "user.email", "alice@example.com"])

    commits = [
        (
            "alice_previous",
            "chore: initial repository setup",
            "2026-12-12 14:00:00",
            "Alice Developer",
            "alice@example.com",
        ),
        (
            "alice_target",
            "feat: implement daily harvester",
            "2026-12-13 10:15:00",
            "Alice Developer",
            "alice@example.com",
        ),
        (
            "bob_target",
            "fix: handle empty repository path",
            "2026-12-13 16:45:00",
            "Bob Engineer",
            "bob@example.com",
        ),
    ]

    hashes: dict[str, str] = {}
    for idx, (key, message, date_str, author_name, author_email) in enumerate(commits):
        file_path = repo / f"file_{idx}.txt"
        file_path.write_text(f"{message}\n", encoding="utf-8")
        _run_git(repo, ["add", file_path.name])
        commit_env = {
            "GIT_AUTHOR_NAME": author_name,
            "GIT_AUTHOR_EMAIL": author_email,
            "GIT_AUTHOR_DATE": date_str,
            "GIT_COMMITTER_NAME": author_name,
            "GIT_COMMITTER_EMAIL": author_email,
            "GIT_COMMITTER_DATE": date_str,
        }
        _run_git(repo, ["commit", "-m", message], env=commit_env)
        hashes[key] = _run_git(repo, ["rev-parse", "HEAD"]).stdout.strip()

    return hashes


class _FakeHttpResponse:
    def __init__(self, status: int, body: bytes) -> None:
        self.status = status
        self._body = body

    def read(self) -> bytes:
        return self._body

    def __enter__(self) -> _FakeHttpResponse:
        return self

    def __exit__(self, exc_type: object, exc: object, tb: object) -> None:
        return None


class HostHarvesterTest(unittest.TestCase):
    def test_parse_args_defaults_and_overrides(self) -> None:
        defaults = host_harvester.parse_args([])
        self.assertEqual(defaults.date, datetime.date.today().isoformat())
        self.assertEqual(defaults.repos, [])
        self.assertIsNone(defaults.author)
        self.assertIsNone(defaults.url)
        self.assertEqual(defaults.token_env, "SECOND_BRAIN_HARVEST_TOKEN")
        self.assertFalse(defaults.dry_run)

        parsed = host_harvester.parse_args(
            [
                "--date",
                "2026-12-13",
                "--repos",
                "/tmp/repo-a,/tmp/repo-b",
                "--repos",
                "/tmp/repo-c",
                "--author",
                "Alice",
                "--url",
                "https://brain.example.com",
                "--token-env",
                "CUSTOM_HARVEST_TOKEN",
                "--dry-run",
            ]
        )
        self.assertEqual(parsed.date, "2026-12-13")
        self.assertEqual(parsed.repos, ["/tmp/repo-a,/tmp/repo-b", "/tmp/repo-c"])
        self.assertEqual(parsed.author, "Alice")
        self.assertEqual(parsed.url, "https://brain.example.com")
        self.assertEqual(parsed.token_env, "CUSTOM_HARVEST_TOKEN")
        self.assertTrue(parsed.dry_run)

    def test_resolve_repo_paths_cli_env_dedup_and_whitespace(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            base = pathlib.Path(tmpdir).resolve()
            repo_a = base / "repo-a"
            repo_b = base / "repo-b"
            repo_a.mkdir()
            repo_b.mkdir()

            with mock.patch.dict(os.environ, {"HARVEST_REPOS": f" {repo_b} , , {repo_a} , {repo_b} "}, clear=False):
                from_env = host_harvester.resolve_repo_paths([])
                self.assertEqual(from_env, [repo_b, repo_a])

                # CLI flag takes precedence over HARVEST_REPOS and deduplicates entries.
                from_cli = host_harvester.resolve_repo_paths([f" {repo_a}, , {repo_a}/., {repo_b} "])
                self.assertEqual(from_cli, [repo_a, repo_b])

            with mock.patch.dict(os.environ, {"HARVEST_REPOS": "  ,  , "}, clear=False):
                self.assertEqual(host_harvester.resolve_repo_paths([]), [])

    def test_collect_repo_commits_filters_date_author_and_handles_invalid_dirs(self) -> None:
        target_date = datetime.date(2026, 12, 13)
        with tempfile.TemporaryDirectory() as tmpdir:
            base = pathlib.Path(tmpdir).resolve()
            repo = base / "my-project"
            repo.mkdir()
            hashes = _init_repo_with_commits(repo)

            # Without author filter: both target-date commits appear, previous-day commit excluded.
            items = host_harvester.collect_repo_commits(repo, target_date, author=None)
            refs = {item["ref"] for item in items}
            self.assertEqual(refs, {hashes["alice_target"], hashes["bob_target"]})
            for item in items:
                self.assertEqual(item["source"], "git:my-project")
                self.assertIn(item["ref"][:7], item["text"])

            # With author filter: only Alice's target-date commit appears.
            alice_items = host_harvester.collect_repo_commits(repo, target_date, author="Alice")
            self.assertEqual(len(alice_items), 1)
            self.assertEqual(alice_items[0]["ref"], hashes["alice_target"])
            self.assertTrue(alice_items[0]["text"].startswith("feat: implement daily harvester ("))

            # Missing directory -> empty list + stderr warning.
            missing_dir = base / "does-not-exist"
            err_buf = io.StringIO()
            with contextlib.redirect_stderr(err_buf):
                missing_items = host_harvester.collect_repo_commits(missing_dir, target_date, author=None)
            self.assertEqual(missing_items, [])
            self.assertIn("Skipping missing directory", err_buf.getvalue())

            # Non-git directory -> empty list + stderr warning.
            plain_dir = base / "not-a-git-repo"
            plain_dir.mkdir()
            err_buf = io.StringIO()
            with contextlib.redirect_stderr(err_buf):
                non_git_items = host_harvester.collect_repo_commits(plain_dir, target_date, author=None)
            self.assertEqual(non_git_items, [])
            self.assertIn("Git log failed", err_buf.getvalue())

    def test_post_harvest_sends_expected_request_and_propagates_errors(self) -> None:
        payload = {
            "date": "2026-12-13",
            "items": [{"source": "git:app", "text": "feat: add tests (abc1234)", "ref": "abc1234"}],
        }

        captured_req = {}

        def fake_urlopen(req, timeout=0):  # type: ignore[no-untyped-def]
            captured_req["url"] = req.full_url
            captured_req["method"] = req.get_method()
            captured_req["headers"] = {k.lower(): v for k, v in req.header_items()}
            captured_req["body"] = json.loads(req.data.decode("utf-8"))
            captured_req["timeout"] = timeout
            return _FakeHttpResponse(201, b'{"data":{"added_count":1}}')

        with mock.patch("urllib.request.urlopen", side_effect=fake_urlopen):
            status, body = host_harvester.post_harvest("https://brain.example.com/", "secret-token-xyz", payload)

        self.assertEqual(status, 201)
        self.assertEqual(body, '{"data":{"added_count":1}}')
        self.assertEqual(captured_req["url"], "https://brain.example.com/api/v1/daily-harvests")
        self.assertEqual(captured_req["method"], "POST")
        self.assertEqual(captured_req["headers"]["authorization"], "Bearer secret-token-xyz")
        self.assertEqual(captured_req["headers"]["content-type"], "application/json")
        self.assertEqual(captured_req["headers"]["accept"], "application/json")
        self.assertEqual(captured_req["headers"]["user-agent"], "second-brain-harvester/1.0")
        self.assertEqual(captured_req["body"], payload)
        self.assertEqual(captured_req["timeout"], 30)

        http_err = urllib.error.HTTPError(
            url="https://brain.example.com/api/v1/daily-harvests",
            code=403,
            msg="Forbidden",
            hdrs=None,  # type: ignore[arg-type]
            fp=io.BytesIO(b'{"message":"Forbidden"}'),
        )
        with mock.patch("urllib.request.urlopen", side_effect=http_err):
            with self.assertRaises(urllib.error.HTTPError):
                host_harvester.post_harvest("https://brain.example.com", "bad-token", payload)

        url_err = urllib.error.URLError("connection refused")
        with mock.patch("urllib.request.urlopen", side_effect=url_err):
            with self.assertRaises(urllib.error.URLError):
                host_harvester.post_harvest("https://brain.example.com", "token", payload)

    def test_main_end_to_end_dry_run_zero_commits_missing_token_and_http_flows(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            base = pathlib.Path(tmpdir).resolve()
            repo = base / "second-brain"
            repo.mkdir()
            hashes = _init_repo_with_commits(repo)

            # 1. --dry-run with commits prints JSON payload and makes zero HTTP calls.
            stdout_buf = io.StringIO()
            with (
                mock.patch("urllib.request.urlopen") as mock_urlopen,
                contextlib.redirect_stdout(stdout_buf),
            ):
                rc = host_harvester.main(
                    ["--date", "2026-12-13", "--repos", str(repo), "--author", "Alice", "--dry-run"]
                )
            self.assertEqual(rc, 0)
            mock_urlopen.assert_not_called()
            printed = json.loads(stdout_buf.getvalue())
            self.assertEqual(printed["date"], "2026-12-13")
            self.assertEqual(len(printed["items"]), 1)
            self.assertEqual(printed["items"][0]["ref"], hashes["alice_target"])

            # 2. 0 commits skips HTTP call and exits 0.
            stdout_buf = io.StringIO()
            with (
                mock.patch("urllib.request.urlopen") as mock_urlopen,
                contextlib.redirect_stdout(stdout_buf),
            ):
                rc = host_harvester.main(["--date", "2026-12-10", "--repos", str(repo)])
            self.assertEqual(rc, 0)
            mock_urlopen.assert_not_called()
            self.assertIn("No commits found", stdout_buf.getvalue())

            # 3. Missing token without --dry-run returns non-zero (2) and makes zero HTTP calls.
            stderr_buf = io.StringIO()
            clean_env = {k: v for k, v in os.environ.items() if k != "SECOND_BRAIN_HARVEST_TOKEN"}
            with (
                mock.patch.dict(os.environ, clean_env, clear=True),
                mock.patch("urllib.request.urlopen") as mock_urlopen,
                contextlib.redirect_stderr(stderr_buf),
            ):
                rc = host_harvester.main(
                    ["--date", "2026-12-13", "--repos", str(repo), "--url", "https://brain.example.com"]
                )
            self.assertEqual(rc, 2)
            mock_urlopen.assert_not_called()
            self.assertIn("Missing bearer token", stderr_buf.getvalue())

            # 4. Invalid --date returns 2.
            stderr_buf = io.StringIO()
            with contextlib.redirect_stderr(stderr_buf):
                rc = host_harvester.main(["--date", "2026-99-99", "--repos", str(repo)])
            self.assertEqual(rc, 2)

            # 5. Missing URL returns 2.
            stderr_buf = io.StringIO()
            with (
                mock.patch.dict(os.environ, {"SECOND_BRAIN_HARVEST_TOKEN": "tok"}, clear=True),
                contextlib.redirect_stderr(stderr_buf),
            ):
                rc = host_harvester.main(["--date", "2026-12-13", "--repos", str(repo)])
            self.assertEqual(rc, 2)

            # 6. Successful POST end-to-end returns 0.
            stdout_buf = io.StringIO()
            with (
                mock.patch.dict(os.environ, {"SECOND_BRAIN_HARVEST_TOKEN": "tok-123"}, clear=True),
                mock.patch("urllib.request.urlopen", return_value=_FakeHttpResponse(201, b'{"data":{"added_count":2}}')) as mock_urlopen,
                contextlib.redirect_stdout(stdout_buf),
            ):
                rc = host_harvester.main(
                    ["--date", "2026-12-13", "--repos", str(repo), "--url", "https://brain.example.com"]
                )
            self.assertEqual(rc, 0)
            mock_urlopen.assert_called_once()
            self.assertIn("Posted 2 item(s)", stdout_buf.getvalue())

            # 7. HTTPError and URLError return 1 cleanly.
            http_err = urllib.error.HTTPError(
                url="https://brain.example.com/api/v1/daily-harvests",
                code=500,
                msg="Server Error",
                hdrs=None,  # type: ignore[arg-type]
                fp=io.BytesIO(b"boom"),
            )
            stderr_buf = io.StringIO()
            with (
                mock.patch.dict(os.environ, {"SECOND_BRAIN_HARVEST_TOKEN": "tok-123"}, clear=True),
                mock.patch("urllib.request.urlopen", side_effect=http_err),
                contextlib.redirect_stderr(stderr_buf),
            ):
                rc = host_harvester.main(
                    ["--date", "2026-12-13", "--repos", str(repo), "--url", "https://brain.example.com"]
                )
            self.assertEqual(rc, 1)
            self.assertIn("HTTP 500", stderr_buf.getvalue())

            stderr_buf = io.StringIO()
            with (
                mock.patch.dict(os.environ, {"SECOND_BRAIN_HARVEST_TOKEN": "tok-123"}, clear=True),
                mock.patch("urllib.request.urlopen", side_effect=urllib.error.URLError("timed out")),
                contextlib.redirect_stderr(stderr_buf),
            ):
                rc = host_harvester.main(
                    ["--date", "2026-12-13", "--repos", str(repo), "--url", "https://brain.example.com"]
                )
            self.assertEqual(rc, 1)
            self.assertIn("Failed to reach", stderr_buf.getvalue())


if __name__ == "__main__":
    unittest.main()
