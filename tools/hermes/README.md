# Opt-in Hermes Session Capture

Bilbo captures Hermes sessions via an explicit, opt-in two-part route:

1. **Read-only exporter (`tools/hermes/export.py`)**: stdlib-only Python 3 script that takes an atomic read-only SQLite snapshot of one explicitly named local Hermes `state.db` and writes stable per-session `hermes-<id>.jsonl` files (delegate subagents under `subagents/hermes-<id>.jsonl`).
2. **Distinct `hermes-session/v1` dialect (`libs/entries/rust/src/session/hermes/`)**: native `session` reader dialect in Bilbo with defense-in-depth sanitization, redaction, compaction summary rendering, interrupted/unknown turn handling, provenance labels, and subagent `id_label` parent linking.

## Opt-in Setup & Refresh

Hermes capture is **never enabled by default** and never scans `~/.hermes` or other profiles automatically.

```sh
# 1. Export one explicit Hermes profile database into a private (0700) folder outside the profile dir:
python3 tools/hermes/export.py \
  --db /path/to/hermes-profile/state.db \
  --out /path/to/bilbo-hermes-exports

# 2. Capture and follow that export folder in Bilbo:
bilbo remember /path/to/bilbo-hermes-exports --kind session --follow

# 3. On later runs, re-export and refresh (unchanged files keep mtime and are skipped; grown sessions append):
python3 tools/hermes/export.py \
  --db /path/to/hermes-profile/state.db \
  --out /path/to/bilbo-hermes-exports
bilbo refresh
```

Optional exporter flags:

- `--source <platform>` (repeatable, e.g. `--source cli --source telegram --source cron`): restrict exported sources.
- `--session-id <id>` (repeatable): restrict exported session IDs.
- `--include-tool-args`: opt in to exporting best-effort redacted `tool_calls` arguments (omitted by default to avoid copying raw commands/payloads; redaction is best-effort, not exhaustive).
- `--include-empty`: also export sessions with no visible messages.
- `--json`: print machine-readable counts.

## Digest vs On-Demand Recall

`bilbo digest` keeps its **first-prompt-only** contract unchanged:

- Prompt 1 of a session receives digest rows for matching historical entries (subagents remain hidden while `digest.session.subagents = false`).
- Prompt 2+ of the same session prints nothing from `bilbo digest`.
- When a conversation pivots to a later topic, query Bilbo on demand with `bilbo recall <query>` (optionally `--in cli`, `--in telegram`, `--in cron`, or `--in <session_id>`) and inspect passages with `bilbo read <ref>`.

## Security & Filtering

- Opens `state.db` read-only (`?mode=ro` + `PRAGMA query_only = ON`). If WAL sidecars are missing or SQLite cannot attach read-only, it reads a private temporary copy instead (see limitations below).
- Refuses symlinked or group/world-writable output directories, symlinked target files, and output folders overlapping `state.db`'s directory.
- Creates output directories with mode `0700` and exported files with mode `0600`.
- Ordinary lowercase IDs stay verbatim. Other IDs (including ones ending in the reserved `--` plus 16 hex digits) get a normalized stem with a SHA-256 suffix. A delegate header carries `parent_file_id` when its parent's ID needs normalization.
- Excludes `api_content`, `system_prompt` / `role=system`, hidden reasoning columns and `<think>` blocks, injected recall (`<memory-context>`, recall system notes, Bilbo PreInvocation digest blocks), `model_only` rows, synthetic retry/compression nudges, and background review harness turns.
- Deduplicates in-place compaction clones and compression-child carried tails while never resurrecting rewound rows (`active=0, compacted=0`).
- Performs best-effort, non-exhaustive redaction of common credential patterns (API keys, Telegram bot tokens, Bearer/Basic headers, PEM private keys, URL passwords, secret env/CLI/query assignments) and recursively masks values under sensitive JSON argument keys (e.g. `password`, `token`, `secret`, `api_key`, `auth`) when `--include-tool-args` is enabled, in both the exporter and the Rust reader, on top of Bilbo's store `opaque::filter`.

## Limitations

- **Two-step refresh**: `bilbo refresh` reads exported JSONL files; re-run `tools/hermes/export.py` before `bilbo refresh` (e.g., from your own wrapper or schedule) to pick up new `state.db` turns.
- **Deleted sessions in `state.db`**: exported JSONL files for sessions later pruned/deleted from `state.db` are intentionally kept (matching Bilbo's `Session::withdraws_gone() == false` durability rule). Use `bilbo forget <ref>` to remove an entry from `recall`/`digest`. Fully rewound sessions still present in `state.db` are rewritten to header-only so their rewound messages leave `recall`/`digest`.
- **Cross-session rewind across compression rotation**: rewinding a carried message inside a compression child omits it from the child export, but does not retroactively mutate an already-closed compression parent's separate export.
- **Session-ID refs in `bilbo read`**: `bilbo read <prefix>` matches UUID-suffixed session filenames directly; non-UUID Hermes session IDs are addressed by Bilbo entry ID/short ref (from `bilbo recall`) or searched via `bilbo recall --in <session_id>`.
- **Best-effort secret redaction (not exhaustive)**: pattern-based and sensitive-key redaction catches common structured credentials and raw tool arguments are omitted by default, but redaction is best-effort, not exhaustive—arbitrary unstructured secrets typed into chat text or passed under non-standard tool argument keys (when `--include-tool-args` is set) cannot be guaranteed redacted.
- **Live WAL copy fallback**: copying the DB and WAL separately is not an atomic snapshot of a changing database. Use a quiescent source when sidecars are missing or read-only attach fails.
- **Reclassified delegates**: the exporter removes the previous JSONL path, but Bilbo retains a session captured under that path. Forget the old entry explicitly if it should no longer appear in recall.
