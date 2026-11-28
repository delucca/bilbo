#!/usr/bin/env python3
"""First-class opt-in read-only exporter from a local Hermes state.db to Bilbo Hermes JSONL.

Explicitly requires ``--db`` and ``--out`` (no default profile scanning or cross-profile discovery).
Opens the SQLite database strictly read-only on a single snapshot transaction, omits raw tool-call
arguments unless ``--include-tool-args`` is explicitly passed, and emits one deterministic JSONL
file per session in the ``hermes-session/v1`` dialect understood by ``bilbo remember`` / ``refresh``.
"""

from __future__ import annotations

import argparse
from contextlib import contextmanager
from datetime import UTC, datetime
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import sqlite3
import stat
import sys
import tempfile
from typing import Any, Iterator
from urllib.parse import quote

SCHEMA = "hermes-session/v1"
REDACTED = "[redacted]"
CONTENT_JSON_PREFIX = "\x00json:"
MAX_VERBATIM_ID_LEN = 120
NORMALIZED_PREFIX_LEN = 80

RESET_END_REASONS = frozenset({
    "session_reset",
    "session_switch",
    "idle",
    "daily",
    "suspended",
    "resume_pending_expired",
})

INTERRUPTED_FINISH_REASONS = frozenset({
    "interrupted",
    "error",
    "cancelled",
    "canceled",
    "aborted",
    "timeout",
    "incomplete",
    "unknown",
})

SUMMARY_END_MARKER = (
    "--- END OF CONTEXT SUMMARY — respond to the message below, not the summary above ---"
)
MERGED_PRIOR_HEADER = "[PRIOR CONTEXT — for reference only; not a new message]"
MERGED_SUMMARY_DELIMITER = "[END OF PRIOR CONTEXT — COMPACTION SUMMARY BELOW]"
COMPACTION_PREFIX = "[CONTEXT COMPACTION"
LEGACY_SUMMARY_PREFIX = "[CONTEXT SUMMARY]:"
AVOID_REPEATING_TAIL = "avoid repeating it:"

REVIEW_HARNESS_PREFIXES = (
    "Review the conversation above and update the skill library",
    "Review the conversation above and consider saving to memory",
)

SYNTHETIC_EXACT = frozenset({
    "Continue from the compressed conversation context above. This marker exists because no human user turn was available.",
    "Continue from the compressed conversation context above. This marker exists because the compacted transcript contained no preserved user turn.",
    "You've reached the maximum number of tool-calling iterations allowed. Please provide a final response summarizing what you've found and accomplished so far, without calling any more tools.",
    "Your previous turn indicated a tool call but none was included. Do not narrate a plan or restate intent — issue the actual tool call now to continue the task.",
    "You just executed tool calls but returned an empty response. Please process the tool results above and continue with the task.",
    "[System: Your previous response contained only internal reasoning and never produced a visible answer or tool call. Do not keep thinking. Produce your final answer as plain text now (or make the tool call you were planning).]",
    "[System: Continue now. Execute the required tool calls and only send your final answer after completing the task.]",
    "[System: Your previous response was truncated by the output length limit. Continue exactly where you left off. Do not restart or repeat prior text. Finish the answer directly.]",
})

SYNTHETIC_PREFIXES = (
    "[System: The previous response was cut off by a network error mid-stream",
    "[System: Your previous tool call ",
    "[System: Your previous message ended the turn with a fragment",
    "[IMPORTANT: Background process ",
    "[Your active task list was preserved across context compression]",
    "[Message withheld: a pre_llm_call policy hook blocked it.]",
)

NON_TEXT_PART_TYPES = frozenset({"image", "image_url", "input_image", "audio", "input_audio"})
EXCLUDED_ROLES = frozenset({"system", "session_meta", "developer"})

# --- Sanitization & credential redaction regexes (stdlib only) ---

_RECALL_PATTERNS = (
    re.compile(r"<\s*memory-context\s*>[\s\S]*?</\s*memory-context\s*>", re.IGNORECASE),
    re.compile(r"</?\s*memory-context\s*>", re.IGNORECASE),
    re.compile(r"<\s*bilbo-recall\s*>[\s\S]*?</\s*bilbo-recall\s*>", re.IGNORECASE),
    re.compile(r"</?\s*bilbo-recall\s*>", re.IGNORECASE),
    re.compile(
        r"\[System note:\s*The following is recalled memory context,\s*NOT new user input\.[^\]]*\]\s*",
        re.IGNORECASE,
    ),
)
_THINK_PATTERNS = (
    re.compile(r"<\s*think(?:ing)?\s*>[\s\S]*?</\s*think(?:ing)?\s*>", re.IGNORECASE),
    re.compile(r"<\s*think(?:ing)?\s*>[\s\S]*$", re.IGNORECASE),
)

_PEM_KEY_RE = re.compile(
    r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----[\s\S]*?(?:-----END [A-Z0-9 ]*PRIVATE KEY-----|$)"
)
_URL_PASS_RE = re.compile(r"([A-Za-z][A-Za-z0-9+.-]*://[^/\s:@\"']+:)([^/\s@\"']+)(@)")
_BEARER_BASIC_RE = re.compile(r"\b(Bearer|Basic)(\s+)([A-Za-z0-9._+/=-]{12,})", re.IGNORECASE)
_TELEGRAM_TOKEN_RE = re.compile(r"(?<![A-Za-z0-9_])\d{8,12}:[A-Za-z0-9_-]{30,50}(?![A-Za-z0-9_-])")
_PREFIX_SECRET_RE = re.compile(
    r"(?<![A-Za-z0-9_])(?:"
    r"sk-[A-Za-z0-9_-](?:\.?[A-Za-z0-9_-]){9,}"
    r"|ctx7sk-[A-Za-z0-9_-]{10,}"
    r"|gh[pousr]_[A-Za-z0-9]{10,}"
    r"|github_pat_[A-Za-z0-9_]{10,}"
    r"|xapp-\d+-[A-Za-z0-9-]{10,}"
    r"|xox[baprs]-[A-Za-z0-9-]{10,}"
    r"|AIza[A-Za-z0-9_-]{30,}"
    r"|GOCSPX-[A-Za-z0-9_-]{8,}"
    r"|ya29\.(?:[a-z]\.)?[A-Za-z0-9_-]{20,}"
    r"|AQ\.[A-Za-z0-9_-]{30,}"
    r"|1//0[A-Za-z0-9_-]{20,}"
    r"|AKIA[A-Z0-9]{16}"
    r"|(?:sk_live|sk_test|rk_live)_[A-Za-z0-9]{10,}"
    r"|SG\.[A-Za-z0-9_-]{10,}(?:\.[A-Za-z0-9_-]{10,})?"
    r"|(?:hf|r8|npm|gsk|ntn|exa|mem0|brv|glsa)_[A-Za-z0-9]{10,}"
    r"|(?:pypi|pplx|fc|hsk|pk-lf|glpat|gloas|gldt|glcbt|glptt|glft|glimt|glagent|glsoat|glffct|glwt)-[A-Za-z0-9_-]{8,}"
    r"|glc_eyJ[A-Za-z0-9+/]{20,}={0,3}"
    r"|(?:dop_v1|doo_v1|bb_live|fal)_[A-Za-z0-9_-]{10,}"
    r"|tvly-(?:(?:dev|prod)-)?[A-Za-z0-9]{10,}"
    r"|(?:xai|fw)-[A-Za-z0-9]{20,}"
    r"|(?:fw|fpk)_[A-Za-z0-9]{20,}"
    r"|sk_[A-Za-z0-9_]{10,}"
    r")"
)
_ENV_ASSIGN_RE = re.compile(
    r"(?<![A-Za-z0-9_])([A-Za-z0-9_]{0,40}(?:API_?KEY|ACCESS_TOKEN|REFRESH_TOKEN|AUTH_TOKEN|BOT_TOKEN|CLIENT_SECRET|SECRET_KEY|PASSWORD|PASSWD|TOKEN|SECRET))\s*=\s*(?:\"[^\"\n]*\"|'[^'\n]*'|[^\s&;,\"')]+)",
    re.IGNORECASE,
)
_CLI_FLAG_RE = re.compile(
    r"(?<![\w-])(--?(?:password|passwd|passphrase|token|api[-_]?key|apikey|client[-_]?secret|access[-_]?key|auth[-_]?token|secret|bearer|credential)s?)(\s*=|\s+)(?:\"[^\"\n]*\"|'[^'\n]*'|\S+)",
    re.IGNORECASE,
)
_QUERY_SECRET_RE = re.compile(
    r"([?&](?:access_token|refresh_token|id_token|token|api_key|apikey|client_secret|password|auth|jwt|secret|sig|x-amz-signature|x-goog-signature)=)([^&\s#\"']+)",
    re.IGNORECASE,
)
_KEY_TOKEN_RE = re.compile(r"[A-Z]+(?=[A-Z][a-z]|\b)|[A-Z]?[a-z]+|[0-9]+")
_SENSITIVE_KEY_TOKENS = frozenset({
    "password",
    "passwd",
    "passphrase",
    "secret",
    "secrets",
    "token",
    "apikey",
    "auth",
    "authorization",
    "credential",
    "credentials",
    "cookie",
    "cookies",
    "privatekey",
    "accesskey",
    "bearer",
})
_SENSITIVE_KEY_PAIRS = frozenset({
    ("api", "key"),
    ("private", "key"),
    ("access", "key"),
    ("secret", "key"),
    ("signing", "key"),
    ("encryption", "key"),
    ("client", "key"),
    ("auth", "key"),
    ("session", "key"),
})


def _is_canonical_id(session_id: str) -> bool:
    return (
        0 < len(session_id) <= MAX_VERBATIM_ID_LEN
        and not session_id.startswith(".")
        and ".." not in session_id
        and not re.search(r"--[0-9a-f]{16}$", session_id)
        and all(
            ("a" <= ch <= "z") or ("0" <= ch <= "9") or ch in "._-"
            for ch in session_id
        )
    )


def safe_file_id(session_id: str) -> str:
    """Keep ordinary IDs verbatim and reserve the hash suffix for normalized IDs."""
    if not session_id or session_id in {".", ".."} or not session_id.strip():
        raise ValueError(f"invalid session id: {session_id!r}")
    if _is_canonical_id(session_id):
        return session_id
    chars: list[str] = []
    for ch in session_id:
        if len(chars) >= NORMALIZED_PREFIX_LEN:
            break
        if ch.isascii() and ch.isalnum():
            chars.append(ch.lower())
        elif ch in "_-":
            chars.append(ch)
        else:
            chars.append("_")
    prefix = "".join(chars).strip("_") or "id"
    digest = hashlib.sha256(session_id.encode("utf-8")).hexdigest()[:16]
    return f"{prefix}--{digest}"


def format_timestamp(value: Any) -> str | None:
    """Convert Unix epoch seconds (int/float) or ISO string to canonical UTC ISO-8601."""
    if value is None or isinstance(value, bool):
        return None
    if isinstance(value, str):
        stripped = value.strip()
        if not stripped:
            return None
        try:
            epoch = float(stripped)
        except ValueError:
            return stripped if re.match(r"^\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}:\d{2}", stripped) else None
    elif isinstance(value, (int, float)):
        epoch = float(value)
    else:
        return None
    if not (0.0 <= epoch <= 4_102_444_800.0):
        return None
    dt = datetime.fromtimestamp(epoch, tz=UTC)
    if dt.microsecond:
        ms = dt.microsecond // 1000
        if ms:
            return dt.strftime("%Y-%m-%dT%H:%M:%S") + f".{ms:03d}Z"
    return dt.strftime("%Y-%m-%dT%H:%M:%SZ")


def _is_digest_header(line: str) -> bool:
    stripped = line.strip()
    return stripped.endswith(
        "may bear on this prompt, best first; bilbo read <ref> outlines one"
    ) and stripped.startswith(("files: ", "sessions: ", "notes: "))


def strip_injected_recall(text: str) -> str:
    for pattern in _RECALL_PATTERNS:
        text = pattern.sub("", text)
    kept: list[str] = []
    in_digest_block = False
    for line in text.splitlines():
        stripped = line.strip()
        if (
            stripped == "The following system message was injected by a PreInvocation hook:"
            or _is_digest_header(stripped)
        ):
            in_digest_block = True
            continue
        if in_digest_block:
            if not stripped:
                in_digest_block = False
                continue
            if "\t" in line:
                continue
            in_digest_block = False
        kept.append(line)
    return "\n".join(kept)


def redact_secrets(text: str) -> str:
    text = _PEM_KEY_RE.sub(REDACTED, text)
    text = _URL_PASS_RE.sub(lambda m: f"{m.group(1)}{REDACTED}{m.group(3)}", text)
    text = _QUERY_SECRET_RE.sub(lambda m: f"{m.group(1)}{REDACTED}", text)
    text = _CLI_FLAG_RE.sub(lambda m: f"{m.group(1)}{m.group(2)}{REDACTED}", text)
    text = _ENV_ASSIGN_RE.sub(lambda m: f"{m.group(1)}={REDACTED}", text)
    text = _BEARER_BASIC_RE.sub(lambda m: f"{m.group(1)}{m.group(2)}{REDACTED}", text)
    text = _PREFIX_SECRET_RE.sub(REDACTED, text)
    text = _TELEGRAM_TOKEN_RE.sub(REDACTED, text)
    return text


def clean_text(text: str, *, strip_reasoning: bool = False) -> str:
    """Single sanitization pipeline: hidden reasoning (optional) -> injected recall -> credentials."""
    if strip_reasoning:
        for pattern in _THINK_PATTERNS:
            text = pattern.sub("", text)
    return redact_secrets(strip_injected_recall(text))


def _is_sensitive_key(key: str) -> bool:
    tokens = [tok.lower() for tok in _KEY_TOKEN_RE.findall(key)]
    if not tokens:
        return False
    if any(tok in _SENSITIVE_KEY_TOKENS for tok in tokens):
        return True
    return any((tokens[i], tokens[i + 1]) in _SENSITIVE_KEY_PAIRS for i in range(len(tokens) - 1))


def redact_json(value: Any) -> Any:
    if isinstance(value, str):
        return clean_text(value)
    if isinstance(value, list):
        return [redact_json(item) for item in value]
    if isinstance(value, dict):
        out: dict[Any, Any] = {}
        for k, v in value.items():
            safe_k = redact_secrets(k) if isinstance(k, str) else k
            if isinstance(k, str) and _is_sensitive_key(k):
                out[safe_k] = None if v is None else REDACTED
            else:
                out[safe_k] = redact_json(v)
        return out
    return value


def decode_content(raw: Any) -> Any:
    if isinstance(raw, str) and raw.startswith(CONTENT_JSON_PREFIX):
        try:
            return json.loads(raw[len(CONTENT_JSON_PREFIX) :])
        except (ValueError, TypeError):
            return raw
    return raw


def decode_json_dict(raw: Any) -> dict[str, Any] | None:
    if raw is None:
        return None
    val = raw
    for _ in range(2):
        if isinstance(val, str):
            try:
                val = json.loads(val)
            except (ValueError, TypeError):
                return None
    return val if isinstance(val, dict) else None


def decode_uid_list(raw: Any) -> list[str]:
    if not raw:
        return []
    if isinstance(raw, str):
        try:
            raw = json.loads(raw)
        except (ValueError, TypeError):
            return []
    if isinstance(raw, list):
        return [str(x) for x in raw if isinstance(x, str) and x]
    return []


def flatten_text(content: Any) -> str:
    if content is None:
        return ""
    if isinstance(content, str):
        return content
    if isinstance(content, list):
        parts: list[str] = []
        for item in content:
            if isinstance(item, str):
                parts.append(item)
            elif isinstance(item, dict):
                ptype = str(item.get("type") or "").strip().lower()
                if ptype in NON_TEXT_PART_TYPES:
                    continue
                for key in ("text", "content", "input_text", "output_text", "summary_text"):
                    val = item.get(key)
                    if isinstance(val, str):
                        parts.append(val)
                        break
        return "\n".join(parts)
    return str(content)


def sanitize_content(content: Any, *, strip_reasoning: bool = False) -> Any:
    """Sanitize string or multimodal content list; strip base64 media payloads, recall, and secrets."""
    if content is None:
        return None
    if isinstance(content, str):
        return clean_text(content, strip_reasoning=strip_reasoning).strip()
    if isinstance(content, list):
        out: list[dict[str, Any]] = []
        for item in content:
            if isinstance(item, str):
                text = clean_text(item, strip_reasoning=strip_reasoning).strip()
                if text:
                    out.append({"type": "text", "text": text})
            elif isinstance(item, dict):
                ptype = str(item.get("type") or "").strip().lower()
                if ptype in {"image", "image_url", "input_image"}:
                    out.append({"type": "image"})
                elif ptype in {"audio", "input_audio"}:
                    out.append({"type": "audio"})
                else:
                    raw_text = next(
                        (
                            item[key]
                            for key in ("text", "content", "input_text", "output_text", "summary_text")
                            if isinstance(item.get(key), str)
                        ),
                        None,
                    )
                    if raw_text is not None:
                        text = clean_text(raw_text, strip_reasoning=strip_reasoning).strip()
                        if text:
                            out.append({"type": "text", "text": text})
        if not out:
            return ""
        if len(out) == 1 and out[0].get("type") == "text":
            return out[0]["text"]
        return out
    return clean_text(str(content), strip_reasoning=strip_reasoning).strip()


def normalize_tool_calls(raw: Any, *, include_arguments: bool = False) -> list[dict[str, Any]]:
    """Normalize tool_calls; omits raw arguments by default unless explicitly opted in."""
    if not raw:
        return []
    parsed = raw
    if isinstance(raw, str):
        try:
            parsed = json.loads(raw)
        except (ValueError, TypeError):
            return []
    if not isinstance(parsed, list):
        return []
    out: list[dict[str, Any]] = []
    for item in parsed:
        if not isinstance(item, dict):
            continue
        func = item.get("function") if isinstance(item.get("function"), dict) else None
        name = item.get("name") or (func.get("name") if func else None) or "unknown"
        call_id = item.get("id") or item.get("call_id")
        entry: dict[str, Any] = {"name": redact_secrets(str(name))}
        if call_id is not None and str(call_id):
            entry["id"] = str(call_id)
        if include_arguments:
            raw_args = item.get("arguments")
            if raw_args is None and func is not None:
                raw_args = func.get("arguments")
            args: Any = raw_args
            if isinstance(raw_args, str):
                stripped = raw_args.strip()
                if (stripped.startswith("{") and stripped.endswith("}")) or (
                    stripped.startswith("[") and stripped.endswith("]")
                ):
                    try:
                        args = json.loads(stripped)
                    except (ValueError, TypeError):
                        args = raw_args
            args = redact_json(args)
            if args is not None and args != "":
                entry["arguments"] = args
        out.append(entry)
    return out


def is_interrupted(display_kind: str | None, finish_reason: str | None) -> bool:
    if display_kind and display_kind.strip().lower() == "failed_turn":
        return True
    return bool(finish_reason and finish_reason.strip().lower() in INTERRUPTED_FINISH_REASONS)


def is_summary_text(text: str) -> bool:
    trimmed = text.lstrip()
    return (
        trimmed.startswith(COMPACTION_PREFIX)
        or trimmed.startswith(LEGACY_SUMMARY_PREFIX)
        or MERGED_SUMMARY_DELIMITER in trimmed
    )


def unwrap_summary_text(text: str) -> str:
    body = text.strip()
    if MERGED_SUMMARY_DELIMITER in body:
        body = body.split(MERGED_SUMMARY_DELIMITER, 1)[1].strip()
    if body.startswith(MERGED_PRIOR_HEADER):
        body = body[len(MERGED_PRIOR_HEADER) :].strip()
    if SUMMARY_END_MARKER in body:
        body = body.split(SUMMARY_END_MARKER, 1)[0].strip()
    if body.startswith(COMPACTION_PREFIX) and AVOID_REPEATING_TAIL in body:
        body = body.split(AVOID_REPEATING_TAIL, 1)[1].strip()
    if body.startswith(LEGACY_SUMMARY_PREFIX):
        body = body[len(LEGACY_SUMMARY_PREFIX) :].strip()
    return body


def is_synthetic_user_text(text: str) -> bool:
    stripped = text.strip()
    return stripped in SYNTHETIC_EXACT or stripped.startswith(SYNTHETIC_PREFIXES)


def is_review_harness_text(text: str) -> bool:
    return text.lstrip().startswith(REVIEW_HARNESS_PREFIXES)


def _content_identity_key(row: dict[str, Any]) -> tuple[Any, ...]:
    """Stable logical content identity across in-place and cross-segment compaction clones."""
    return (
        row.get("role"),
        row.get("content"),
        row.get("timestamp"),
        row.get("tool_call_id"),
        row.get("tool_calls"),
        row.get("tool_name"),
    )


def _display_identity_hash(row: dict[str, Any]) -> str:
    stored = row.get("display_identity")
    if isinstance(stored, (bytes, bytearray)) and stored:
        return "blob:" + bytes(stored).hex()
    key = _content_identity_key(row)
    return "key:" + hashlib.sha256(repr(key).encode("utf-8", "surrogatepass")).hexdigest()


def _later_tool_copy_ids(rows: list[dict[str, Any]]) -> set[int]:
    """Mirror Hermes ``compaction_display.later_tool_copy_ids``: keep archived full tool original."""
    candidates = [
        r for r in rows if r.get("role") == "tool" and (r.get("active") or r.get("compacted"))
    ]
    if not candidates:
        return set()
    first_slot: dict[tuple[Any, Any], int] = {}
    for row in candidates:
        uid = row.get("message_uid")
        slot = row.get("display_order")
        if slot is None:
            slot = row.get("id")
        if uid and slot is not None and not row.get("active") and row.get("compacted"):
            meta = decode_json_dict(row.get("display_metadata")) or {}
            if not meta.get("model_only"):
                owner = (uid, row.get("timestamp"))
                first_slot[owner] = min(first_slot.get(owner, int(slot)), int(slot))
    dropped: set[int] = set()
    for row in candidates:
        uid = row.get("message_uid")
        slot = row.get("display_order")
        if slot is None:
            slot = row.get("id")
        if uid and slot is not None:
            owner = (uid, row.get("timestamp"))
            if owner in first_slot and first_slot[owner] < int(slot):
                dropped.add(int(row["id"]))
    return dropped


def deduplicate_session_rows(
    rows: list[dict[str, Any]],
    *,
    ancestor_uids: set[str] | None = None,
    ancestor_keys: set[tuple[Any, ...]] | None = None,
) -> tuple[list[tuple[int, dict[str, Any], bool]], set[str], set[tuple[Any, ...]]]:
    """Deduplicate compaction generations and drop rewound rows without resurrecting them.

    Returns ``(ordered_entries, kept_uids, kept_keys)`` where each entry is
    ``(first_durable_row_id, representative_row, is_compaction_summary)``.
    """
    later_tool_copies = _later_tool_copy_ids(rows)
    seen: dict[Any, dict[str, Any]] = {}
    first_id: dict[Any, int] = {}
    summary_flag: dict[Any, bool] = {}
    removed: dict[Any, bool] = {}
    identities: dict[Any, list[Any]] = {}
    uid_to_group: dict[str, Any] = {}
    removed_first: dict[Any, int] = {}

    for row in rows:
        row_id = int(row["id"])
        active = bool(row.get("active", 1))
        compacted = bool(row.get("compacted", 0))
        gone = (not active) and (not compacted)

        uid = row.get("message_uid")
        absorbed = decode_uid_list(row.get("absorbed_message_uids"))
        content_key = _content_identity_key(row)
        disp_hash = _display_identity_hash(row)

        copies: list[Any] = [("hash", disp_hash), ("ckey", content_key)]
        if uid:
            copies.append(("uid", uid))
        for auid in absorbed:
            copies.append(("uid", auid))

        for copy in copies:
            removed[copy] = gone

        if gone:
            for copy in copies:
                removed_first.setdefault(copy, row_id)
            continue

        meta = decode_json_dict(row.get("display_metadata")) or {}
        if meta.get("model_only") or row_id in later_tool_copies:
            continue

        decoded = decode_content(row.get("content"))
        raw_text = flatten_text(decoded)
        is_summary = bool(row.get("_compressed_summary")) or (
            row.get("role") == "user" and is_summary_text(raw_text)
        )

        # Standalone compaction summaries stay their own group; merged carriers that reuse an
        # earlier row's message_uid emit ONLY the summary body as a distinct summary entry so
        # the original user message is never duplicated.
        if is_summary:
            group_key: Any = ("summary", uid or disp_hash, row_id if (uid and uid in uid_to_group) else 0)
        elif uid and uid in uid_to_group:
            group_key = uid_to_group[uid]
        else:
            group_key = ("uid", uid) if uid else ("ckey", content_key)
            if uid:
                uid_to_group[uid] = group_key

        cur = seen.get(group_key)
        cur_rank = (int(bool(cur.get("active", 1))), int(cur["id"])) if cur is not None else (-1, -1)
        new_rank = (int(active), row_id)
        if cur is None or new_rank > cur_rank:
            seen[group_key] = row
            identities[group_key] = copies
            summary_flag[group_key] = is_summary

        earliest = min([row_id, *(removed_first[c] for c in copies if c in removed_first)])
        first_id[group_key] = min(first_id.get(group_key, earliest), earliest)

    ordered_keys = sorted(seen, key=first_id.__getitem__)
    result: list[tuple[int, dict[str, Any], bool]] = []
    kept_uids: set[str] = set()
    kept_keys: set[tuple[Any, ...]] = set()

    for key in ordered_keys:
        if any(removed.get(copy, False) for copy in identities[key]):
            continue
        row = seen[key]
        is_summary = summary_flag[key]
        uid = row.get("message_uid")
        ckey = _content_identity_key(row)
        if not is_summary:
            if ancestor_uids and uid and uid in ancestor_uids:
                continue
            if ancestor_keys and ckey in ancestor_keys:
                continue
        result.append((first_id[key], row, is_summary))
        if not is_summary:
            if uid:
                kept_uids.add(uid)
            kept_keys.add(ckey)

    return result, kept_uids, kept_keys


def classify_lineage(
    session: dict[str, Any],
    sessions_by_id: dict[str, dict[str, Any]],
) -> str:
    """Classify session lineage matching Hermes ``_schema_ddl.py``."""
    source = (session.get("source") or "").strip()
    created_source = (session.get("created_source") or "").strip()
    parent_id = session.get("parent_session_id")
    cfg = decode_json_dict(session.get("model_config")) or {}

    if cfg.get("_delegate_from") or source == "subagent" or created_source == "subagent":
        return "subagent"
    if cfg.get("_branched_from"):
        return "branch"
    if cfg.get("_reset_from"):
        return "reset"
    if not parent_id:
        return "root"

    parent = sessions_by_id.get(parent_id)
    if parent is not None:
        parent_end = (parent.get("end_reason") or "").strip()
        if parent_end == "compression":
            return "compression"
        if parent_end == "branched":
            return "branch"
        if (
            parent_end in RESET_END_REASONS
            and session.get("session_key")
            and session.get("session_key") == parent.get("session_key")
        ):
            return "reset"
    return "subagent"


def effective_platform(session: dict[str, Any], lineage_kind: str) -> str:
    source = (session.get("source") or "").strip()
    created_source = (session.get("created_source") or "").strip()
    if lineage_kind == "subagent":
        return "subagent"
    if source == "local" and created_source:
        return created_source
    return source or created_source or "unknown"


def _canonical_jsonl(records: list[dict[str, Any]]) -> bytes:
    lines = [
        json.dumps(record, ensure_ascii=False, sort_keys=True, separators=(",", ":"))
        for record in records
    ]
    return ("\n".join(lines) + "\n").encode("utf-8")


def build_session_records(
    session: dict[str, Any],
    lineage_kind: str,
    deduped_rows: list[tuple[int, dict[str, Any], bool]],
    *,
    include_tool_args: bool = False,
) -> list[dict[str, Any]]:
    """Build deterministic ``hermes-session/v1`` JSONL records for one session."""
    session_id = str(session["id"])
    platform = effective_platform(session, lineage_kind)
    header: dict[str, Any] = {
        "schema": SCHEMA,
        "record": "session",
        "session_id": session_id,
        "lineage_kind": lineage_kind,
        "platform": redact_secrets(platform),
    }
    source = (session.get("source") or "").strip()
    if source:
        header["source"] = redact_secrets(source)
    created_source = (session.get("created_source") or "").strip()
    if created_source and created_source != source:
        header["created_source"] = redact_secrets(created_source)
    parent_id = session.get("parent_session_id")
    if isinstance(parent_id, str) and parent_id.strip():
        header["parent_session_id"] = parent_id
        if lineage_kind == "subagent" and not _is_canonical_id(parent_id):
            header["parent_file_id"] = safe_file_id(parent_id)
    started = format_timestamp(session.get("started_at"))
    if started:
        header["timestamp"] = started
    for key in ("cwd", "git_repo_root", "chat_type", "thread_id"):
        val = session.get(key)
        if isinstance(val, str) and val.strip():
            header[key] = redact_secrets(val.strip())

    records: list[dict[str, Any]] = [header]
    skip_next_curator_assistant = False

    for durable_id, row, is_summary in deduped_rows:
        role = str(row.get("role") or "").strip()
        if not role or role in EXCLUDED_ROLES:
            continue
        display_kind = (row.get("display_kind") or "").strip() or None
        if display_kind == "hidden" and not is_summary:
            continue

        decoded = decode_content(row.get("content"))
        raw_text = flatten_text(decoded)

        if is_summary:
            skip_next_curator_assistant = False
            unwrapped = unwrap_summary_text(raw_text)
            cleaned = clean_text(unwrapped, strip_reasoning=True).strip()
            if not cleaned:
                continue
            comp: dict[str, Any] = {"kind": "summary"}
            if lineage_kind == "compression" and header.get("parent_session_id"):
                comp["parent_session_id"] = header["parent_session_id"]
            rec: dict[str, Any] = {
                "schema": SCHEMA,
                "record": "message",
                "session_id": session_id,
                "message_id": durable_id,
                "role": "user",
                "content": cleaned,
                "compaction": comp,
            }
            if row.get("message_uid"):
                rec["message_uid"] = str(row["message_uid"])
            ts = format_timestamp(row.get("timestamp"))
            if ts:
                rec["timestamp"] = ts
            records.append(rec)
            continue

        if role == "user":
            if is_review_harness_text(raw_text):
                skip_next_curator_assistant = True
                continue
            skip_next_curator_assistant = False
            if is_synthetic_user_text(raw_text):
                continue
            sanitized = sanitize_content(decoded, strip_reasoning=False)
            if not sanitized:
                continue
            rec = {
                "schema": SCHEMA,
                "record": "message",
                "session_id": session_id,
                "message_id": durable_id,
                "role": "user",
                "content": sanitized,
            }
        elif role == "assistant":
            if skip_next_curator_assistant:
                skip_next_curator_assistant = False
                continue
            sanitized = sanitize_content(decoded, strip_reasoning=True)
            tool_calls = normalize_tool_calls(row.get("tool_calls"), include_arguments=include_tool_args)
            finish_reason = (row.get("finish_reason") or "").strip() or None
            interrupted = is_interrupted(display_kind, finish_reason)
            if not sanitized and not tool_calls and not interrupted:
                continue
            rec = {
                "schema": SCHEMA,
                "record": "message",
                "session_id": session_id,
                "message_id": durable_id,
                "role": "assistant",
            }
            if sanitized:
                rec["content"] = sanitized
            if tool_calls:
                rec["tool_calls"] = tool_calls
            if finish_reason:
                rec["finish_reason"] = finish_reason
        elif role == "tool":
            skip_next_curator_assistant = False
            sanitized = sanitize_content(decoded, strip_reasoning=False)
            rec = {
                "schema": SCHEMA,
                "record": "message",
                "session_id": session_id,
                "message_id": durable_id,
                "role": "tool",
                "content": sanitized or "",
            }
            if row.get("tool_call_id"):
                rec["tool_call_id"] = str(row["tool_call_id"])
            if row.get("tool_name"):
                rec["tool_name"] = redact_secrets(str(row["tool_name"]))
        else:
            skip_next_curator_assistant = False
            continue

        if row.get("message_uid"):
            rec["message_uid"] = str(row["message_uid"])
        if row.get("platform_message_id"):
            rec["platform_message_id"] = str(row["platform_message_id"])
        if display_kind and display_kind != "hidden":
            rec["display_kind"] = display_kind
        ts = format_timestamp(row.get("timestamp"))
        if ts:
            rec["timestamp"] = ts
        records.append(rec)

    return records


def _ensure_private_dir(path: Path) -> None:
    """Create or validate a user-owned, non-symlink, non-group/world-writable directory."""
    if path.is_symlink():
        raise ValueError(f"refusing symlinked output folder: {path}")
    if path.exists():
        st = os.lstat(path)
        if not stat.S_ISDIR(st.st_mode):
            raise ValueError(f"output path is not a folder: {path}")
        if hasattr(os, "geteuid") and st.st_uid != os.geteuid():
            raise PermissionError(f"output folder is not owned by this user: {path}")
        if st.st_mode & 0o022:
            raise PermissionError(
                f"refusing group- or world-writable output folder (chmod 0700): {path}"
            )
        return
    path.mkdir(parents=True, mode=0o700, exist_ok=False)
    os.chmod(path, 0o700)


def _check_path_separation(db_path: Path, out_dir: Path) -> None:
    resolved_db = db_path.resolve()
    resolved_out = out_dir.resolve()
    if resolved_out == resolved_db.parent:
        raise ValueError(
            f"output folder {out_dir} must not be the same folder as state.db ({resolved_db.parent})"
        )
    if resolved_db == resolved_out or resolved_out in resolved_db.parents:
        raise ValueError(
            f"output folder {out_dir} must not contain state.db ({resolved_db})"
        )


def _is_regular_non_symlink(path: Path) -> bool:
    try:
        st = os.lstat(path)
    except OSError:
        return False
    return stat.S_ISREG(st.st_mode)


@contextmanager
def open_readonly_snapshot(db_path: Path) -> Iterator[sqlite3.Connection]:
    """Open ``db_path`` strictly read-only on a single snapshot transaction.

    Never writes to ``db_path`` or its directory (including WAL sidecars). When a WAL sidecar is
    present without ``-shm`` or the source directory blocks read-only WAL attach, copies the DB
    and any regular-file ``-wal`` into a private ``0700`` temporary directory so SQLite can
    recover the WAL on the disposable copy alone, then queries with ``PRAGMA query_only = ON``.
    """
    if not db_path.exists():
        raise FileNotFoundError(f"Hermes state database not found: {db_path}")
    resolved = db_path.resolve()
    st = os.stat(resolved)
    if not stat.S_ISREG(st.st_mode):
        raise ValueError(f"Expected a regular SQLite file: {db_path}")

    wal_sidecar = Path(str(resolved) + "-wal")
    shm_sidecar = Path(str(resolved) + "-shm")
    # SQLite may create both sidecars even with mode=ro on a cleanly closed WAL database.
    with resolved.open("rb") as source:
        source.seek(18)  # SQLite header: write/read format versions (2 = WAL).
        wal_mode = source.read(2) == b"\x02\x02"
    needs_snapshot_copy = wal_mode and not (
        _is_regular_non_symlink(wal_sidecar) and _is_regular_non_symlink(shm_sidecar)
    )

    temp_dir: tempfile.TemporaryDirectory[str] | None = None
    conn: sqlite3.Connection | None = None
    try:
        if not needs_snapshot_copy:
            uri = f"file:{quote(str(resolved))}?mode=ro"
            try:
                conn = sqlite3.connect(uri, uri=True, timeout=5.0, isolation_level=None)
                conn.row_factory = sqlite3.Row
                conn.execute("PRAGMA query_only = ON")
                conn.execute("PRAGMA busy_timeout = 5000")
                conn.execute("BEGIN DEFERRED")
                conn.execute("SELECT 1 FROM sqlite_master LIMIT 1").fetchone()
            except sqlite3.OperationalError:
                if conn is not None:
                    conn.close()
                    conn = None
                needs_snapshot_copy = True

        if needs_snapshot_copy:
            temp_dir = tempfile.TemporaryDirectory(prefix="bilbo-hermes-snap-")
            os.chmod(temp_dir.name, 0o700)
            snap_db = Path(temp_dir.name) / resolved.name
            shutil.copy2(resolved, snap_db)
            os.chmod(snap_db, 0o600)
            if _is_regular_non_symlink(wal_sidecar):
                snap_wal = Path(str(snap_db) + "-wal")
                shutil.copy2(wal_sidecar, snap_wal)
                os.chmod(snap_wal, 0o600)
            # Open disposable copy cleanly (allows SQLite to recover copied -wal into the temp
            # copy if needed), then enforce query_only before any SELECTs.
            conn = sqlite3.connect(str(snap_db), timeout=5.0, isolation_level=None)
            conn.row_factory = sqlite3.Row
            conn.execute("PRAGMA busy_timeout = 5000")
            conn.execute("SELECT 1 FROM sqlite_master LIMIT 1").fetchone()
            conn.execute("PRAGMA query_only = ON")
            conn.execute("BEGIN DEFERRED")

        assert conn is not None
        yield conn
    finally:
        if conn is not None:
            try:
                if conn.in_transaction:
                    conn.execute("ROLLBACK")
            except sqlite3.Error:
                pass
            conn.close()
        if temp_dir is not None:
            temp_dir.cleanup()


def _table_columns(conn: sqlite3.Connection, table: str) -> set[str]:
    rows = conn.execute(f"PRAGMA table_info({table})").fetchall()
    return {str(r[1]) for r in rows}


def _select_expr(existing: set[str], wanted: tuple[tuple[str, str], ...]) -> str:
    return ", ".join(col if col in existing else f"{default} AS {col}" for col, default in wanted)


# Explicitly NEVER includes system_prompt, system_prompt_hash, api_content, or reasoning columns.
_SESSION_COLUMNS: tuple[tuple[str, str], ...] = (
    ("id", "''"),
    ("source", "''"),
    ("created_source", "NULL"),
    ("session_key", "NULL"),
    ("chat_type", "NULL"),
    ("thread_id", "NULL"),
    ("model_config", "NULL"),
    ("parent_session_id", "NULL"),
    ("started_at", "NULL"),
    ("end_reason", "NULL"),
    ("cwd", "NULL"),
    ("git_repo_root", "NULL"),
)

_MESSAGE_COLUMNS: tuple[tuple[str, str], ...] = (
    ("id", "0"),
    ("session_id", "''"),
    ("role", "''"),
    ("content", "NULL"),
    ("tool_call_id", "NULL"),
    ("tool_calls", "NULL"),
    ("tool_name", "NULL"),
    ("timestamp", "NULL"),
    ("finish_reason", "NULL"),
    ("platform_message_id", "NULL"),
    ("_compressed_summary", "0"),
    ("active", "1"),
    ("compacted", "0"),
    ("display_kind", "NULL"),
    ("display_metadata", "NULL"),
    ("display_identity", "NULL"),
    ("display_order", "NULL"),
    ("message_uid", "NULL"),
    ("absorbed_message_uids", "NULL"),
)


def _write_stable(path: Path, payload: bytes) -> str:
    """Write ``payload`` only when changed; atomic 0600 replace preserves crash-safety and prefix growth."""
    _ensure_private_dir(path.parent)
    if path.is_symlink():
        raise ValueError(f"refusing to overwrite symbolic link: {path}")
    if path.exists():
        st = os.lstat(path)
        if not stat.S_ISREG(st.st_mode):
            raise ValueError(f"refusing to overwrite non-regular file: {path}")
        existing = path.read_bytes()
        if existing == payload:
            return "unchanged"
        status = "appended" if payload.startswith(existing) else "rewritten"
    else:
        status = "exported"

    fd, tmp_name = tempfile.mkstemp(prefix=".hermes-export-", suffix=".tmp", dir=str(path.parent))
    try:
        os.fchmod(fd, 0o600)
        with os.fdopen(fd, "wb") as handle:
            handle.write(payload)
            handle.flush()
            os.fsync(handle.fileno())
        os.replace(tmp_name, path)
    except BaseException:
        try:
            os.unlink(tmp_name)
        except OSError:
            pass
        raise
    return status


def export_database(
    db_path: Path,
    out_dir: Path,
    *,
    sources: set[str] | None = None,
    session_ids: set[str] | None = None,
    include_empty: bool = False,
    include_tool_args: bool = False,
) -> dict[str, Any]:
    """Export sessions from one explicit local Hermes ``state.db`` into ``out_dir``."""
    _check_path_separation(db_path, out_dir)
    _ensure_private_dir(out_dir)
    subagents = out_dir / "subagents"
    if subagents.is_symlink() or subagents.exists():
        _ensure_private_dir(subagents)  # Cleanup also accesses this folder for main sessions.

    stats: dict[str, Any] = {
        "db": str(db_path),
        "out_dir": str(out_dir),
        "sessions_total": 0,
        "exported": 0,
        "appended": 0,
        "rewritten": 0,
        "unchanged": 0,
        "skipped_empty": 0,
        "messages_exported": 0,
    }

    with open_readonly_snapshot(db_path) as conn:
        session_cols = _table_columns(conn, "sessions")
        message_cols = _table_columns(conn, "messages")
        if "id" not in session_cols or "session_id" not in message_cols:
            raise ValueError(f"{db_path} does not contain Hermes sessions/messages tables")

        s_sql = f"SELECT {_select_expr(session_cols, _SESSION_COLUMNS)} FROM sessions ORDER BY started_at ASC, id ASC"
        all_sessions = [dict(r) for r in conn.execute(s_sql).fetchall()]
        sessions_by_id = {str(s["id"]): s for s in all_sessions if s.get("id")}
        lineages = {sid: classify_lineage(s, sessions_by_id) for sid, s in sessions_by_id.items()}

        # Topological order by parent_session_id so compression ancestors deduplicate children cleanly.
        ordered_sessions: list[dict[str, Any]] = []
        visited: set[str] = set()

        def visit(sid: str, stack: set[str]) -> None:
            if sid in visited or sid in stack:
                return
            session = sessions_by_id.get(sid)
            if session is None:
                return
            stack.add(sid)
            parent_id = session.get("parent_session_id")
            if isinstance(parent_id, str) and parent_id in sessions_by_id:
                visit(parent_id, stack)
            stack.discard(sid)
            visited.add(sid)
            ordered_sessions.append(session)

        for s in all_sessions:
            sid = str(s.get("id") or "")
            if sid:
                visit(sid, set())

        m_select = _select_expr(message_cols, _MESSAGE_COLUMNS)
        m_sql = f"SELECT {m_select} FROM messages WHERE session_id = ? ORDER BY id ASC"

        # Ancestor deduplication state for compression-rotation chains only (not subagents).
        chain_uids: dict[str, set[str]] = {}
        chain_keys: dict[str, set[tuple[Any, ...]]] = {}
        seen_targets: dict[str, str] = {}

        for session in ordered_sessions:
            sid = str(session["id"])
            lineage_kind = lineages[sid]
            platform = effective_platform(session, lineage_kind)

            parent_id = session.get("parent_session_id")
            anc_uids = (
                chain_uids.get(parent_id, set())
                if (lineage_kind == "compression" and parent_id)
                else set()
            )
            anc_keys = (
                chain_keys.get(parent_id, set())
                if (lineage_kind == "compression" and parent_id)
                else set()
            )

            raw_rows = [dict(r) for r in conn.execute(m_sql, (sid,)).fetchall()]
            deduped, kept_uids, kept_keys = deduplicate_session_rows(
                raw_rows,
                ancestor_uids=anc_uids,
                ancestor_keys=anc_keys,
            )
            chain_uids[sid] = anc_uids | kept_uids
            chain_keys[sid] = anc_keys | kept_keys

            if session_ids and sid not in session_ids:
                continue
            if sources:
                candidates = {
                    platform.lower(),
                    str(session.get("source") or "").strip().lower(),
                    str(session.get("created_source") or "").strip().lower(),
                }
                if not (candidates & sources):
                    continue

            records = build_session_records(
                session,
                lineage_kind,
                deduped,
                include_tool_args=include_tool_args,
            )
            msg_count = len(records) - 1

            file_name = f"hermes-{safe_file_id(sid)}.jsonl"
            main_path = out_dir / file_name
            sub_path = out_dir / "subagents" / file_name
            target, other = (sub_path, main_path) if lineage_kind == "subagent" else (main_path, sub_path)

            target_key = str(target).casefold()
            if target_key in seen_targets and seen_targets[target_key] != sid:
                raise ValueError(
                    f"filename collision for sessions {seen_targets[target_key]!r} and {sid!r} at {target}"
                )
            seen_targets[target_key] = sid

            already_exported = _is_regular_non_symlink(target) or _is_regular_non_symlink(other)
            if msg_count == 0 and not include_empty and not already_exported:
                stats["skipped_empty"] += 1
                continue

            stats["sessions_total"] += 1
            stats["messages_exported"] += msg_count

            status = _write_stable(target, _canonical_jsonl(records))
            stats[status] += 1

            # If a session moved between main and subagents/ (e.g., delegate re-tagging), remove
            # the stale regular file in the old slot so it is not captured twice.
            if _is_regular_non_symlink(other):
                other.unlink()

    return stats


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description=(
            "Opt-in read-only exporter from one explicit local Hermes state.db "
            "to stable per-session JSONL files for Bilbo."
        )
    )
    parser.add_argument(
        "--db",
        required=True,
        type=Path,
        help="Explicit path to one local Hermes state.db (no default discovery).",
    )
    parser.add_argument(
        "--out",
        required=True,
        type=Path,
        help="Private output folder for stable per-session hermes-<id>.jsonl files.",
    )
    parser.add_argument(
        "--source",
        action="append",
        default=[],
        help="Optional source/platform filter (repeatable, e.g. --source cli --source telegram --source cron).",
    )
    parser.add_argument(
        "--session-id",
        action="append",
        default=[],
        help="Optional session id filter (repeatable).",
    )
    parser.add_argument(
        "--include-empty",
        action="store_true",
        help="Also export sessions with no visible messages.",
    )
    parser.add_argument(
        "--include-tool-args",
        action="store_true",
        help="Opt in to exporting best-effort redacted tool_call arguments (omitted by default; not exhaustive).",
    )
    parser.add_argument(
        "--json",
        action="store_true",
        help="Print summary counts as JSON.",
    )
    args = parser.parse_args(argv)

    try:
        stats = export_database(
            args.db.expanduser(),
            args.out.expanduser(),
            sources={s.strip().lower() for s in args.source if s.strip()} or None,
            session_ids={s.strip() for s in args.session_id if s.strip()} or None,
            include_empty=args.include_empty,
            include_tool_args=args.include_tool_args,
        )
    except (OSError, ValueError, sqlite3.Error) as exc:
        print(f"hermes-export: {exc}", file=sys.stderr)
        return 1

    if args.json:
        print(json.dumps(stats, sort_keys=True))
    else:
        print(
            f"sessions {stats['sessions_total']} "
            f"(new {stats['exported']}, appended {stats['appended']}, "
            f"rewritten {stats['rewritten']}, unchanged {stats['unchanged']}, "
            f"skipped empty {stats['skipped_empty']}); "
            f"messages {stats['messages_exported']}"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
