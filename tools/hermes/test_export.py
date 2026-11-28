#!/usr/bin/env python3
"""Unit, security, and end-to-end CLI tests for the opt-in Hermes state.db exporter."""

from __future__ import annotations

import json
import os
from pathlib import Path
import sqlite3
import stat
import subprocess
import sys
import tempfile
import time
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import export as hermes_export  # noqa: E402


DDL = """
CREATE TABLE sessions (
    id TEXT PRIMARY KEY,
    source TEXT NOT NULL,
    created_source TEXT,
    session_key TEXT,
    chat_type TEXT,
    thread_id TEXT,
    model_config TEXT,
    system_prompt TEXT,
    system_prompt_hash TEXT,
    parent_session_id TEXT,
    started_at REAL NOT NULL,
    ended_at REAL,
    end_reason TEXT,
    cwd TEXT,
    git_repo_root TEXT
);
CREATE TABLE messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id TEXT NOT NULL,
    role TEXT NOT NULL,
    content TEXT,
    tool_call_id TEXT,
    tool_calls TEXT,
    tool_name TEXT,
    timestamp REAL NOT NULL,
    finish_reason TEXT,
    reasoning TEXT,
    reasoning_content TEXT,
    reasoning_details TEXT,
    codex_reasoning_items TEXT,
    codex_message_items TEXT,
    platform_message_id TEXT,
    _compressed_summary INTEGER NOT NULL DEFAULT 0,
    active INTEGER NOT NULL DEFAULT 1,
    compacted INTEGER NOT NULL DEFAULT 0,
    api_content TEXT,
    display_kind TEXT,
    display_metadata TEXT,
    display_identity BLOB,
    display_order INTEGER,
    message_uid TEXT,
    absorbed_message_uids TEXT
);
"""


def _make_db(path: Path, *, wal: bool = False) -> sqlite3.Connection:
    conn = sqlite3.connect(str(path))
    if wal:
        conn.execute("PRAGMA journal_mode=WAL")
    conn.executescript(DDL)
    conn.commit()
    return conn


def _read_jsonl(path: Path) -> list[dict]:
    return [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines() if line.strip()]


def _find_bilbo_binary() -> Path | None:
    env_bin = os.environ.get("BILBO_BIN")
    if env_bin:
        p = Path(env_bin)
        return p if p.is_file() else None
    target = os.environ.get("CARGO_TARGET_DIR")
    if target:
        p = Path(target) / "debug" / "bilbo"
        if p.is_file():
            return p
    return None


class HermesExporterTests(unittest.TestCase):
    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory(prefix="bilbo-hermes-test-")
        os.chmod(self._tmp.name, 0o700)
        self.root = Path(self._tmp.name)

    def tearDown(self) -> None:
        # Restore any read-only dirs created by tests before cleanup.
        for dirpath, dirnames, filenames in os.walk(self.root):
            os.chmod(dirpath, 0o700)
            for name in filenames:
                p = Path(dirpath) / name
                if not p.is_symlink():
                    os.chmod(p, 0o600)
        self._tmp.cleanup()

    def _private_dir(self, name: str) -> Path:
        d = self.root / name
        d.mkdir(parents=True, mode=0o700, exist_ok=True)
        os.chmod(d, 0o700)
        return d

    def test_requires_explicit_db_and_out_flags(self) -> None:
        proc = subprocess.run(
            [sys.executable, str(Path(__file__).parent / "export.py")],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(proc.returncode, 2)
        self.assertIn("--db", proc.stderr)
        self.assertIn("--out", proc.stderr)

    def test_safe_file_id_avoids_normalization_and_case_collisions(self) -> None:
        self.assertEqual(hermes_export.safe_file_id("cli-20261106_091000"), "cli-20261106_091000")
        punct = hermes_export.safe_file_id("tg:chat/42")
        plain = hermes_export.safe_file_id("tg_chat_42")
        self.assertEqual(plain, "tg_chat_42")
        self.assertNotEqual(punct, plain)
        self.assertTrue(punct.startswith("tg_chat_42--"))
        self.assertNotEqual(hermes_export.safe_file_id(punct), punct)
        header, = hermes_export.build_session_records({"id": "child", "parent_session_id": "tg:chat/42"}, "subagent", [])
        self.assertEqual(header["parent_file_id"], punct)

        upper = hermes_export.safe_file_id("SessionA")
        lower = hermes_export.safe_file_id("sessiona")
        self.assertEqual(lower, "sessiona")
        self.assertNotEqual(upper.casefold(), lower.casefold())

        hidden = hermes_export.safe_file_id(".hidden")
        self.assertFalse(hidden.startswith("."))

        long_id = hermes_export.safe_file_id("a" * 200)
        self.assertLess(len(long_id), 120)

    def test_security_guards_on_paths_permissions_and_symlinks(self) -> None:
        db_dir = self._private_dir("profile")
        db_path = db_dir / "state.db"
        conn = _make_db(db_path)
        conn.execute(
            "INSERT INTO sessions(id, source, started_at) VALUES (?, ?, ?)",
            ("cli-1", "cli", 1793956200.0),
        )
        conn.execute(
            "INSERT INTO messages(session_id, role, content, timestamp) VALUES (?, ?, ?, ?)",
            ("cli-1", "user", "hello", 1793956201.0),
        )
        conn.commit()
        conn.close()

        # Refuse writing into state.db's parent folder or ancestor folder.
        with self.assertRaises(ValueError):
            hermes_export.export_database(db_path, db_dir)
        with self.assertRaises(ValueError):
            hermes_export.export_database(db_path, self.root)

        # Refuse group-writable output folder.
        group_dir = self.root / "group-writable"
        group_dir.mkdir()
        os.chmod(group_dir, 0o775)
        with self.assertRaises(PermissionError):
            hermes_export.export_database(db_path, group_dir)

        # Refuse symlinked output folder.
        real_out = self._private_dir("real-out")
        link_out = self.root / "link-out"
        os.symlink(real_out, link_out)
        with self.assertRaises(ValueError):
            hermes_export.export_database(db_path, link_out)

        # Refuse symlinked target file.
        decoy = self.root / "decoy.jsonl"
        decoy.write_text("keep\n", encoding="utf-8")
        os.symlink(decoy, real_out / "hermes-cli-1.jsonl")
        with self.assertRaises(ValueError):
            hermes_export.export_database(db_path, real_out)

        # Normal export creates 0700 dirs and 0600 files.
        clean_out = self.root / "fresh-out"
        stats = hermes_export.export_database(db_path, clean_out)
        self.assertEqual(stats["exported"], 1)
        self.assertEqual(stat.S_IMODE(os.lstat(clean_out).st_mode), 0o700)
        self.assertEqual(stat.S_IMODE(os.lstat(clean_out / "hermes-cli-1.jsonl").st_mode), 0o600)
        os.symlink(clean_out, real_out / "subagents")
        (real_out / "hermes-cli-1.jsonl").unlink()
        with self.assertRaises(ValueError):
            hermes_export.export_database(db_path, real_out)
        self.assertTrue((clean_out / "hermes-cli-1.jsonl").exists())

    def test_tool_args_omitted_by_default_and_redacted_when_opted_in(self) -> None:
        db_dir = self._private_dir("db-tool-args")
        db_path = db_dir / "state.db"
        conn = _make_db(db_path)
        conn.execute(
            "INSERT INTO sessions(id, source, started_at, cwd) VALUES (?, ?, ?, ?)",
            ("cli-args", "cli", 1793956200.0, "/home/me/src/garden"),
        )
        conn.execute(
            "INSERT INTO messages(session_id, role, content, tool_calls, timestamp, finish_reason) "
            "VALUES (?, ?, ?, ?, ?, ?)",
            (
                "cli-args",
                "assistant",
                "Running deploy script.",
                json.dumps([{
                    "id": "call_1",
                    "type": "function",
                    "function": {
                        "name": "terminal",
                        "arguments": json.dumps({
                            "command": "curl -H 'Authorization: Bearer supersecrettoken12345' https://api.example?token=abc123",
                            "raw_note": "sensitive_arg_payload_marker",
                            "author": "visible_author_name",
                            "password": "plain_db_password_leak",
                            "api_key": "plain_api_key_leak",
                            "auth": {"username": "ops", "raw": "plain_auth_blob_leak"},
                            "nested": {
                                "headers": {
                                    "Authorization": "Custom plain_header_auth_leak",
                                    "X-API-Key": "plain_x_api_key_leak",
                                },
                                "items": [
                                    {"token": "plain_item_token_leak"},
                                    {"clientSecret": "plain_client_secret_leak"},
                                ],
                            },
                        }),
                    },
                }]),
                1793956202.0,
                "tool_calls",
            ),
        )
        conn.commit()
        conn.close()

        # Default: raw arguments omitted completely.
        out_default = self.root / "out-default"
        hermes_export.export_database(db_path, out_default)
        raw_default = (out_default / "hermes-cli-args.jsonl").read_text(encoding="utf-8")
        self.assertNotIn("sensitive_arg_payload_marker", raw_default)
        self.assertNotIn("supersecrettoken12345", raw_default)
        self.assertNotIn("plain_db_password_leak", raw_default)
        recs = _read_jsonl(out_default / "hermes-cli-args.jsonl")
        self.assertEqual(recs[1]["tool_calls"], [{"id": "call_1", "name": "terminal"}])

        # Explicit opt-in: arguments included, pattern secrets and sensitive JSON keys redacted.
        out_optin = self.root / "out-optin"
        hermes_export.export_database(db_path, out_optin, include_tool_args=True)
        raw_optin = (out_optin / "hermes-cli-args.jsonl").read_text(encoding="utf-8")
        self.assertIn("sensitive_arg_payload_marker", raw_optin)
        self.assertIn("visible_author_name", raw_optin)
        for leaked in (
            "supersecrettoken12345",
            "abc123",
            "plain_db_password_leak",
            "plain_api_key_leak",
            "plain_auth_blob_leak",
            "plain_header_auth_leak",
            "plain_x_api_key_leak",
            "plain_item_token_leak",
            "plain_client_secret_leak",
        ):
            self.assertNotIn(leaked, raw_optin)
        self.assertIn("[redacted]", raw_optin)
        optin_args = _read_jsonl(out_optin / "hermes-cli-args.jsonl")[1]["tool_calls"][0]["arguments"]
        self.assertEqual(optin_args["password"], "[redacted]")
        self.assertEqual(optin_args["api_key"], "[redacted]")
        self.assertEqual(optin_args["auth"], "[redacted]")
        self.assertEqual(optin_args["nested"]["headers"]["Authorization"], "[redacted]")
        self.assertEqual(optin_args["nested"]["headers"]["X-API-Key"], "[redacted]")
        self.assertEqual(optin_args["nested"]["items"][0]["token"], "[redacted]")
        self.assertEqual(optin_args["nested"]["items"][1]["clientSecret"], "[redacted]")

    def test_readonly_wal_snapshot_in_readonly_directory_does_not_mutate_source(self) -> None:
        db_dir = self._private_dir("ro-wal-src")
        db_path = db_dir / "state.db"
        conn = _make_db(db_path, wal=True)
        conn.execute(
            "INSERT INTO sessions(id, source, started_at) VALUES (?, ?, ?)",
            ("wal-1", "telegram", 1793956200.0),
        )
        conn.execute(
            "INSERT INTO messages(session_id, role, content, timestamp, platform_message_id) "
            "VALUES (?, ?, ?, ?, ?)",
            ("wal-1", "user", "WAL uncommitted checkpoint turn", 1793956205.0, "tg_77"),
        )
        conn.commit()
        # Keep WAL data in -wal without checkpointing; remove -shm and lock dir read-only.
        conn.execute("PRAGMA wal_checkpoint(PASSIVE)")
        conn.close()
        # Re-open in WAL mode with WAL autocheckpoint disabled to leave an active -wal file.
        with hermes_export.open_readonly_snapshot(db_path) as snapshot:
            self.assertEqual(snapshot.execute("SELECT count(*) FROM messages").fetchone()[0], 1)
            self.assertEqual(list(db_dir.iterdir()), [db_path])
        conn2 = sqlite3.connect(str(db_path))
        conn2.execute("PRAGMA wal_autocheckpoint=0")
        conn2.execute(
            "INSERT INTO messages(session_id, role, content, timestamp) VALUES (?, ?, ?, ?)",
            ("wal-1", "assistant", "Fresh row living in WAL sidecar", 1793956210.0),
        )
        conn2.commit()
        # Snapshot the -wal file, then close cleanly or copy before removing -shm to simulate
        # a read-only directory holding state.db + state.db-wal without -shm.
        wal_path = Path(str(db_path) + "-wal")
        wal_bytes = wal_path.read_bytes() if wal_path.exists() else b""
        conn2.close()
        if wal_bytes:
            wal_path.write_bytes(wal_bytes)
        shm_path = Path(str(db_path) + "-shm")
        if shm_path.exists():
            shm_path.unlink()

        before_files = sorted(p.name for p in db_dir.iterdir())
        os.chmod(db_path, 0o400)
        if wal_path.exists():
            os.chmod(wal_path, 0o400)
        os.chmod(db_dir, 0o500)

        out_dir = self.root / "ro-wal-out"
        stats = hermes_export.export_database(db_path, out_dir)
        self.assertEqual(stats["exported"], 1)
        self.assertEqual(sorted(p.name for p in db_dir.iterdir()), before_files)
        text = (out_dir / "hermes-wal-1.jsonl").read_text(encoding="utf-8")
        self.assertIn("Fresh row living in WAL sidecar", text)

    def test_compaction_clones_rewinds_stale_rewind_and_continuation_subagent_dedup(self) -> None:
        db_dir = self._private_dir("db-compaction")
        db_path = db_dir / "state.db"
        conn = _make_db(db_path)

        # Session A: in-place compaction + cloned tail + pruned tool stub + rewound row + exclusions.
        conn.execute(
            "INSERT INTO sessions(id, source, created_source, started_at, end_reason, cwd, system_prompt) "
            "VALUES (?, ?, ?, ?, ?, ?, ?)",
            (
                "sess-a",
                "local",
                "cli",
                1793956200.0,
                "compression",
                "/home/me/src/garden",
                "TOP SECRET SYSTEM PROMPT NEVER EXPORT",
            ),
        )
        rows = [
            # id=1: system message (excluded)
            ("sess-a", "system", "SYS SECRET", None, None, None, 1793956200.0, None, None, None, 0, 1, 0, None, None, None, 1, "u-sys"),
            # id=2: compacted historical user turn (active=0, compacted=1) -> KEEP ONCE
            ("sess-a", "user", "<memory-context>injected recall</memory-context>\nOriginal turn one about carrots.", None, None, None, 1793956201.0, None, None, None, 0, 0, 1, "RAW_API_CONTENT_SECRET", None, None, 2, "u-1"),
            # id=3: compacted full tool original (active=0, compacted=1) -> KEEP ORIGINAL
            ("sess-a", "tool", "full tool output: carrot rows 1..10", "tc1", None, "terminal", 1793956202.0, None, None, None, 0, 0, 1, None, None, None, 3, "u-tool-1"),
            # id=4: rewound user turn (active=0, compacted=0) -> NEVER RESURRECT
            ("sess-a", "user", "REWOUND_NEVER_APPEAR", None, None, None, 1793956203.0, None, None, None, 0, 0, 0, None, None, None, 4, "u-rewound"),
            # id=5: compacted copy of turn that is later rewound at id=11 -> NEVER RESURRECT
            ("sess-a", "user", "COMPACTED_THEN_REWOUND_NEVER_APPEAR", None, None, None, 1793956204.0, None, None, None, 0, 0, 1, None, None, None, 5, "u-late-rewind"),
            # id=6: protected-tail original superseded during compaction (active=0, compacted=0, cloned at id=9)
            ("sess-a", "user", "Protected tail message survives once.", None, None, None, 1793956205.0, None, None, None, 0, 0, 0, None, None, None, 6, "u-tail"),
            # id=7: model_only merged row -> EXCLUDED
            ("sess-a", "user", "MODEL_ONLY_HIDDEN", None, None, None, 1793956206.0, None, None, None, 0, 1, 0, None, None, json.dumps({"model_only": True}), 7, "u-model-only"),
            # id=8: compaction summary row -> KEEP with compaction.kind=summary
            ("sess-a", "user", "[CONTEXT COMPACTION — REFERENCE ONLY] Earlier turns were compacted ... avoid repeating it:\nChecked carrot rows 1..10.", None, None, None, 1793956207.0, None, None, None, 1, 1, 0, None, None, None, 8, "u-summary"),
            # id=9: live clone of protected-tail id=6 (active=1, compacted=0, same message_uid="u-tail") -> DEDUPED to message_id=6!
            ("sess-a", "user", "Protected tail message survives once.", None, None, None, 1793956205.0, None, None, None, 0, 1, 0, None, None, None, 6, "u-tail"),
            # id=10: later pruned tool stub copy (same message_uid + timestamp, higher display_order) -> DROPPED
            ("sess-a", "tool", "[pruned tool result]", "tc1", None, "terminal", 1793956202.0, None, None, None, 0, 1, 0, None, None, None, 10, "u-tool-1"),
            # id=11: later rewind of id=5 (active=0, compacted=0, same message_uid="u-late-rewind")
            ("sess-a", "user", "COMPACTED_THEN_REWOUND_NEVER_APPEAR", None, None, None, 1793956204.0, None, None, None, 0, 0, 0, None, None, None, 11, "u-late-rewind"),
            # id=12: assistant reply with hidden reasoning & credentials
            ("sess-a", "assistant", "<think>hidden chain</think>Done with sk-abc1234567890xyz and bot 123456789:ABCDEFGHIJKLMNOPQRSTUVWXYZ1234567890", None, None, None, 1793956208.0, "stop", "HIDDEN_COL_REASONING", "HIDDEN_REASONING_CONTENT", 0, 1, 0, "API_SIDECAR", None, None, 12, "u-asst"),
            # id=13: empty interrupted assistant turn (finish_reason="interrupted", no content) -> PRESERVED
            ("sess-a", "assistant", "", None, None, None, 1793956209.0, "interrupted", None, None, 0, 1, 0, None, None, None, 13, "u-int"),
        ]
        conn.executemany(
            "INSERT INTO messages(session_id, role, content, tool_call_id, tool_calls, tool_name, "
            "timestamp, finish_reason, reasoning, reasoning_content, _compressed_summary, active, "
            "compacted, api_content, display_kind, display_metadata, display_order, message_uid) "
            "VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            rows,
        )

        # Session B: compression continuation child of sess-a (carries cloned u-tail + summary + new turn).
        conn.execute(
            "INSERT INTO sessions(id, source, parent_session_id, started_at, cwd) VALUES (?, ?, ?, ?, ?)",
            ("sess-b", "cli", "sess-a", 1793956300.0, "/home/me/src/garden"),
        )
        conn.executemany(
            "INSERT INTO messages(session_id, role, content, timestamp, _compressed_summary, active, compacted, message_uid) "
            "VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            [
                ("sess-b", "user", "Protected tail message survives once.", 1793956205.0, 0, 1, 0, "u-tail"),
                ("sess-b", "user", "[CONTEXT SUMMARY]: Continuing carrot harvest after rotation.", 1793956301.0, 1, 1, 0, "u-b-sum"),
                ("sess-b", "user", "New turn in compression child.", 1793956302.0, 0, 1, 0, "u-b-new"),
            ],
        )

        # Session C: subagent delegate of sess-a -> goes into subagents/, keeps its own turns.
        conn.execute(
            "INSERT INTO sessions(id, source, parent_session_id, model_config, started_at, cwd) VALUES (?, ?, ?, ?, ?, ?)",
            ("sub-c", "cli", "sess-a", json.dumps({"_delegate_from": "sess-a"}), 1793956250.0, "/home/me/src/garden"),
        )
        conn.execute(
            "INSERT INTO messages(session_id, role, content, timestamp, message_uid) VALUES (?, ?, ?, ?, ?)",
            ("sub-c", "user", "Delegate task checking mulch depth.", 1793956251.0, "u-sub-1"),
        )

        # Session D: initially has a message, then gets completely rewound (stale export test).
        conn.execute(
            "INSERT INTO sessions(id, source, started_at) VALUES (?, ?, ?)",
            ("sess-d", "telegram", 1793956400.0),
        )
        conn.execute(
            "INSERT INTO messages(session_id, role, content, timestamp, message_uid) VALUES (?, ?, ?, ?, ?)",
            ("sess-d", "user", "Transient message to be fully rewound.", 1793956401.0, "u-d-1"),
        )
        conn.commit()

        out_dir = self.root / "out-compaction"
        stats1 = hermes_export.export_database(db_path, out_dir)
        self.assertEqual(stats1["exported"], 4)

        # Verify Session A contents, deduplication, exclusions, and redaction.
        raw_a = (out_dir / "hermes-sess-a.jsonl").read_text(encoding="utf-8")
        for forbidden in (
            "TOP SECRET SYSTEM PROMPT",
            "SYS SECRET",
            "injected recall",
            "RAW_API_CONTENT_SECRET",
            "REWOUND_NEVER_APPEAR",
            "COMPACTED_THEN_REWOUND_NEVER_APPEAR",
            "MODEL_ONLY_HIDDEN",
            "[pruned tool result]",
            "hidden chain",
            "HIDDEN_COL_REASONING",
            "HIDDEN_REASONING_CONTENT",
            "API_SIDECAR",
            "sk-abc1234567890xyz",
            "123456789:ABCDEFGHIJKLMNOPQRSTUVWXYZ",
        ):
            self.assertNotIn(forbidden, raw_a, f"leaked {forbidden}")
        self.assertEqual(raw_a.count("Protected tail message survives once."), 1)
        recs_a = _read_jsonl(out_dir / "hermes-sess-a.jsonl")
        self.assertEqual(recs_a[0]["platform"], "cli")
        self.assertEqual(recs_a[0]["source"], "local")
        self.assertEqual(recs_a[0]["created_source"], "cli")
        # Protected tail kept durable first row id=6!
        tail_recs = [r for r in recs_a[1:] if r.get("message_uid") == "u-tail"]
        self.assertEqual(len(tail_recs), 1)
        self.assertEqual(tail_recs[0]["message_id"], 6)
        # Compaction summary carries compaction provenance.
        sum_recs = [r for r in recs_a[1:] if r.get("compaction")]
        self.assertEqual(len(sum_recs), 1)
        self.assertEqual(sum_recs[0]["compaction"]["kind"], "summary")
        # Empty interrupted assistant turn preserved.
        int_recs = [r for r in recs_a[1:] if r.get("message_uid") == "u-int"]
        self.assertEqual(len(int_recs), 1)
        self.assertEqual(int_recs[0]["finish_reason"], "interrupted")

        # Verify Session B (compression child): cloned u-tail NOT duplicated!
        recs_b = _read_jsonl(out_dir / "hermes-sess-b.jsonl")
        self.assertEqual(recs_b[0]["lineage_kind"], "compression")
        self.assertEqual(recs_b[0]["parent_session_id"], "sess-a")
        self.assertFalse(any(r.get("message_uid") == "u-tail" for r in recs_b[1:]))
        self.assertEqual(len(recs_b), 3)  # header + summary + new turn

        # Verify Session C (subagent): placed in subagents/ folder.
        self.assertTrue((out_dir / "subagents" / "hermes-sub-c.jsonl").is_file())
        self.assertFalse((out_dir / "hermes-sub-c.jsonl").exists())

        # Re-run unchanged -> idempotent (mtime preserved!).
        mtime_a = (out_dir / "hermes-sess-a.jsonl").stat().st_mtime_ns
        time.sleep(0.01)
        stats2 = hermes_export.export_database(db_path, out_dir)
        self.assertEqual(stats2["unchanged"], 4)
        self.assertEqual((out_dir / "hermes-sess-a.jsonl").stat().st_mtime_ns, mtime_a)

        # Full rewind of Session D -> stale export rewritten to header-only (no stale message!).
        conn.execute("UPDATE messages SET active = 0, compacted = 0 WHERE session_id = 'sess-d'")
        conn.commit()
        stats3 = hermes_export.export_database(db_path, out_dir)
        self.assertEqual(stats3["rewritten"], 1)
        recs_d = _read_jsonl(out_dir / "hermes-sess-d.jsonl")
        self.assertEqual(len(recs_d), 1)
        self.assertEqual(recs_d[0]["record"], "session")

        # Reclassifying a session (e.g. v33 delegate retag) cleans up stale old slot.
        conn.execute(
            "UPDATE sessions SET model_config = ?, parent_session_id = ? WHERE id = 'sess-d'",
            (json.dumps({"_delegate_from": "sess-a"}), "sess-a"),
        )
        conn.execute(
            "INSERT INTO messages(session_id, role, content, timestamp, message_uid) VALUES (?, ?, ?, ?, ?)",
            ("sess-d", "user", "Reclassified delegate turn.", 1793956410.0, "u-d-2"),
        )
        conn.commit()
        hermes_export.export_database(db_path, out_dir)
        self.assertFalse((out_dir / "hermes-sess-d.jsonl").exists())
        self.assertTrue((out_dir / "subagents" / "hermes-sess-d.jsonl").is_file())
        conn.close()

    def test_end_to_end_sqlite_export_into_real_bilbo_binary(self) -> None:
        bilbo = _find_bilbo_binary()
        if bilbo is None:
            self.skipTest("BILBO_BIN / CARGO_TARGET_DIR debug binary not available")

        # Build isolated scratch Bilbo environment per AGENTS.md.
        scratch = self._private_dir("bilbo-e2e")
        home = self._private_dir("bilbo-e2e/home")
        store = self._private_dir("bilbo-e2e/store")
        state = self._private_dir("bilbo-e2e/state")
        cache = self._private_dir("bilbo-e2e/cache")
        cfg_dir = self._private_dir("bilbo-e2e/config")
        cfg_file = cfg_dir / "config.toml"
        cfg_file.write_text("", encoding="utf-8")

        base_env = {
            "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
            "HOME": str(home),
            "BILBO_HOME": str(store),
            "XDG_STATE_HOME": str(state),
            "XDG_CACHE_HOME": str(cache),
            "BILBO_CONFIG": str(cfg_file),
            "BILBO_SEARCH_WORKERS": "2",
        }

        def run_bilbo(args: list[str], *, stdin_text: str | None = None, extra_env: dict[str, str] | None = None):
            env = {**base_env, **(extra_env or {})}
            return subprocess.run(
                [str(bilbo), *args],
                input=stdin_text,
                env=env,
                capture_output=True,
                text=True,
                timeout=30,
                check=False,
            )

        # Build synthetic Hermes SQLite DB with CLI, Telegram, cron, interrupted, compaction, rewind, subagent.
        db_dir = self._private_dir("hermes-profile")
        db_path = db_dir / "state.db"
        out_dir = self.root / "hermes-exported"
        conn = _make_db(db_path, wal=True)
        conn.executemany(
            "INSERT INTO sessions(id, source, parent_session_id, model_config, started_at, cwd) "
            "VALUES (?, ?, ?, ?, ?, ?)",
            [
                ("cli-orchard", "cli", None, None, 1793956200.0, "/home/me/src/orchard"),
                ("tg-greenhouse", "telegram", None, None, 1794042600.0, None),
                ("cron-frost", "cron", None, None, 1794129000.0, None),
                ("sub-soil", "subagent", "cli-orchard", json.dumps({"_delegate_from": "cli-orchard"}), 1793956260.0, "/home/me/src/orchard"),
            ],
        )
        conn.executemany(
            "INSERT INTO messages(session_id, role, content, timestamp, finish_reason, _compressed_summary, active, compacted, platform_message_id, message_uid) "
            "VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            [
                ("cli-orchard", "user", "Inspect orchard sprinkler pressure gauge.", 1793956201.0, None, 0, 0, 1, None, "u1"),
                ("cli-orchard", "user", "REWOUND_EPHEMERAL_SECRET", 1793956202.0, None, 0, 0, 0, None, "u-rw"),
                ("cli-orchard", "user", "Carried tail note about brass valve.", 1793956203.0, None, 0, 0, 0, None, "u-carry"),
                ("cli-orchard", "user", "[CONTEXT SUMMARY]: Orchard sprinkler pressure checked at 3.1 bar.", 1793956204.0, None, 1, 1, 0, None, "u-sum"),
                ("cli-orchard", "user", "Carried tail note about brass valve.", 1793956203.0, None, 0, 1, 0, None, "u-carry"),
                ("cli-orchard", "user", "Second topic: investigate sqlite busy timeout contention.", 1793956250.0, None, 0, 1, 0, None, "u-t2"),
                ("cli-orchard", "assistant", "Raising busy_timeout to 5000ms eliminated the sqlite busy timeout contention.", 1793956255.0, "stop", 0, 1, 0, None, "u-t2-a"),
                ("tg-greenhouse", "user", "Telegram alert: misting pump relay clicked twice.", 1794042605.0, None, 0, 1, 0, "tg_501", "u-tg1"),
                ("cron-frost", "user", "Nightly frost telemetry sweep.", 1794129005.0, None, 0, 1, 0, None, "u-cr1"),
                ("cron-frost", "assistant", "", 1794129009.0, "interrupted", 0, 1, 0, None, "u-cr2"),
                ("sub-soil", "user", "Subagent checked clay loam salinity.", 1793956265.0, None, 0, 1, 0, None, "u-sub1"),
            ],
        )
        conn.commit()

        # 1. Export & import opt-in with --follow.
        exp1 = hermes_export.export_database(db_path, out_dir)
        self.assertEqual(exp1["exported"], 4)
        rem1 = run_bilbo(["remember", str(out_dir), "--kind", "session", "--follow"])
        self.assertEqual(rem1.returncode, 0, rem1.stderr)
        self.assertTrue(rem1.stdout.startswith("new 4, appended 0, new generation 0, unchanged 0, refused 0"), rem1.stdout)

        # 2. Import twice / idempotence.
        exp2 = hermes_export.export_database(db_path, out_dir)
        self.assertEqual(exp2["unchanged"], 4)
        ref1 = run_bilbo(["refresh"])
        self.assertEqual(ref1.returncode, 0, ref1.stderr)
        self.assertTrue(ref1.stdout.startswith("new 0, appended 0, new generation 0, unchanged 4, refused 0"), ref1.stdout)

        # 3. Growth appends only the new turn.
        conn.execute(
            "INSERT INTO messages(session_id, role, content, timestamp, platform_message_id, message_uid) "
            "VALUES (?, ?, ?, ?, ?, ?)",
            ("tg-greenhouse", "assistant", "Replaced misting relay coil in greenhouse.", 1794042660.0, "tg_502", "u-tg2"),
        )
        conn.commit()
        exp3 = hermes_export.export_database(db_path, out_dir)
        self.assertEqual(exp3["appended"], 1)
        ref2 = run_bilbo(["refresh"])
        self.assertEqual(ref2.returncode, 0, ref2.stderr)
        self.assertTrue(ref2.stdout.startswith("new 0, appended 1, new generation 0, unchanged 3, refused 0"), ref2.stdout)

        # 4. Rewind in SQLite -> rewritten export -> NewGeneration removes rewound turn from recall.
        conn.execute("UPDATE messages SET active = 0, compacted = 0 WHERE message_uid = 'u-tg2'")
        conn.commit()
        exp4 = hermes_export.export_database(db_path, out_dir)
        self.assertEqual(exp4["rewritten"], 1)
        ref3 = run_bilbo(["refresh"])
        self.assertEqual(ref3.returncode, 0, ref3.stderr)
        self.assertTrue(ref3.stdout.startswith("new 0, appended 0, new generation 1, unchanged 3, refused 0"), ref3.stdout)
        rec_gone = run_bilbo(["recall", "--", "relay", "coil", "greenhouse"])
        self.assertNotIn("Replaced misting relay coil", rec_gone.stdout)
        rec_rw = run_bilbo(["recall", "--", "REWOUND_EPHEMERAL_SECRET"])
        self.assertNotIn("REWOUND_EPHEMERAL_SECRET", rec_rw.stdout)

        # 5. Interrupted turn in cron session renders cleanly via read.
        rec_cron = run_bilbo(["recall", "--in", "cron", "--", "frost", "telemetry"])
        self.assertEqual(rec_cron.returncode, 0, rec_cron.stderr)
        cron_ref = rec_cron.stdout.splitlines()[0].split("=== ")[1].split("\t")[0].split("#")[0]
        read_cron = run_bilbo(["read", f"{cron_ref}#r1-3"])
        self.assertEqual(read_cron.returncode, 0, read_cron.stderr)
        self.assertIn("assistant: [interrupted]", read_cron.stdout)

        # 6. Digest first-prompt contract + explicit second-topic on-demand recall.
        digest_env = {
            "BILBO_DIGEST_SESSION_MOST": "6",
            "BILBO_DIGEST_SESSION_FLOOR": "0",
            "BILBO_DIGEST_SESSION_OLD_AFTER": "36500d",
            "BILBO_DIGEST_SESSION_SUBAGENTS": "false",
            "BILBO_DIGEST_SESSION_PARTS": "false",
            "BILBO_DIGEST_MARKDOWN_MOST": "0",
            "BILBO_DIGEST_NOTE_MOST": "0",
        }
        d1 = run_bilbo(
            ["digest"],
            stdin_text=json.dumps({"session_id": "00000000-0000-4000-8000-000000000777", "prompt": "orchard sprinkler pressure gauge"}),
            extra_env=digest_env,
        )
        self.assertEqual(d1.returncode, 0, d1.stderr)
        self.assertIn("sessions:", d1.stdout)
        self.assertIn("/home/me/src/orchard", d1.stdout)

        d2 = run_bilbo(
            ["digest"],
            stdin_text=json.dumps({"session_id": "00000000-0000-4000-8000-000000000777", "prompt": "sqlite busy timeout contention"}),
            extra_env=digest_env,
        )
        self.assertEqual(d2.returncode, 0, d2.stderr)
        self.assertEqual(d2.stdout, "")

        rec_t2 = run_bilbo(["recall", "--", "sqlite", "busy", "timeout", "contention"])
        self.assertEqual(rec_t2.returncode, 0, rec_t2.stderr)
        self.assertIn("5000ms", rec_t2.stdout)
        t2_ref = rec_t2.stdout.splitlines()[0].split("=== ")[1].split("\t")[0]
        read_t2 = run_bilbo(["read", t2_ref])
        self.assertEqual(read_t2.returncode, 0, read_t2.stderr)
        self.assertIn("Raising busy_timeout to 5000ms", read_t2.stdout)

        # Subagent hidden in digest when subagents=false, still searchable via recall.
        d_sub = run_bilbo(
            ["digest"],
            stdin_text=json.dumps({"session_id": "00000000-0000-4000-8000-000000000778", "prompt": "clay loam salinity"}),
            extra_env=digest_env,
        )
        self.assertEqual(d_sub.returncode, 0, d_sub.stderr)
        self.assertNotIn("clay loam salinity", d_sub.stdout)
        rec_sub = run_bilbo(["recall", "--", "clay", "loam", "salinity"])
        self.assertEqual(rec_sub.returncode, 0, rec_sub.stderr)
        self.assertIn("clay loam salinity", rec_sub.stdout)

        conn.close()


if __name__ == "__main__":
    unittest.main()
