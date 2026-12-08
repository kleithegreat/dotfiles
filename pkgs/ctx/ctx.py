#!/usr/bin/env python3
"""ctx: a summary tree over a project's Claude Code transcripts (docs/ctx.md)."""

import argparse
import concurrent.futures
import contextlib
import fcntl
import heapq
import itertools
import json
import os
import re
import sqlite3
import subprocess
import sys
import time
from datetime import datetime, timezone
from fnmatch import fnmatch
from pathlib import Path

PROJECTS = Path.home() / ".claude" / "projects"
SHARE = Path(os.environ.get("XDG_DATA_HOME", Path.home() / ".local" / "share"))
DATA = SHARE / "ctx"
OPENCODE = SHARE / "opencode"
AGY = Path.home() / ".gemini" / "antigravity-cli" / "conversations"
SOFT, HARD = 16_000, 32_000
IDLE = 3600
EVENT_CAP = 6_000
RESULT_CAP = 300
BATCH = 120_000
SUMMARY_CAP = 2_000

LEAF_PROMPT = """You index transcripts of Claude Code sessions for later retrieval. Each <chunk> is a contiguous stretch of one session: USER is the human, CLAUDE, GPT or GEMINI the agent, PROMPT what started a GPT session or subagent, PEER a message from another agent, "> tool" the agent's tool calls, "< result" the first and last bytes of their output.

For each chunk write a summary of at most 1200 bytes:
- First line: what this stretch was about, with the date.
- Then terse bullets, only those that apply: done (as reported, and whether a result showed it); decided (adopted by the human or recorded) versus merely proposed; failed, retried, or worked around (say how; flag special cases and patches around a problem); claims the transcript does not verify; open questions; commits, files, jobs, ids named.
Prefer exact names, numbers and ids over adjectives. Never invent; omit what the chunk lacks.

Reply with JSON only: {"<id>": "<summary>", ...} covering every chunk id."""

MERGE_PROMPT = """You maintain a summary tree over transcripts of Claude Code sessions. Each <pair> holds the summaries of two consecutive stretches. For each pair write one summary of at most 1200 bytes covering both: first line the span's topic and dates, then the most consequential bullets: decisions (adopted versus proposed), failures and workarounds, results, unverified claims, ids. Drop routine detail first; never invent.

Reply with JSON only: {"<id>": "<summary>", ...} covering every pair id."""


def stamp(ts):
    return ts[:16].replace("T", " ") if ts else "?"


def clip(s, cap):
    return s if len(s) <= cap else s[: cap // 2] + f"\n[… {len(s) - cap} bytes …]\n" + s[-cap // 2 :]


def oneline(s, cap):
    s = " ".join(str(s).split())
    return s if len(s) <= cap else s[: cap - 1] + "…"


class Project:
    def __init__(self, slug):
        self.slug = slug
        self.src = PROJECTS / slug
        self.dir = DATA / slug
        self.chunks_path = self.dir / "chunks.jsonl"
        self.nodes_path = self.dir / "nodes.jsonl"
        self.state_path = self.dir / "state.json"

    def exists(self):
        return self.dir.is_dir()

    def load_chunks(self):
        if self.chunks_path.exists():
            with open(self.chunks_path) as f:
                self.chunks = [json.loads(l) for l in f]
        else:
            self.chunks = []

    def load_nodes(self):
        self.nodes = {}
        if self.nodes_path.exists():
            with open(self.nodes_path) as f:
                for line in f:
                    n = json.loads(line)
                    self.nodes[(n["l"], n["i"])] = n["text"]

    def load(self):
        self.load_chunks()
        self.load_nodes()
        self.state = json.loads(self.state_path.read_text()) if self.state_path.exists() else {}

    def save_state(self):
        tmp = self.state_path.with_suffix(".tmp")
        tmp.write_text(json.dumps(self.state))
        tmp.replace(self.state_path)

    def append_chunks(self, new):
        with open(self.chunks_path, "a") as f:
            for c in new:
                c["i"] = len(self.chunks)
                self.chunks.append(c)
                f.write(json.dumps(c) + "\n")

    def append_nodes(self, new):
        with open(self.nodes_path, "a") as f:
            for (l, i), text in new.items():
                self.nodes[(l, i)] = text
                f.write(json.dumps({"l": l, "i": i, "text": text}) + "\n")


# ── Extraction ─────────────────────────────────────────────────


def tool_line(name, inp):
    what = next((inp[k] for k in ("description", "command", "CommandLine", "file_path", "filePath", "AbsolutePath", "Path", "path", "pattern", "prompt") if inp.get(k)), json.dumps(inp))
    return f"> tool {name}: {oneline(what, 200)}"


def result_line(text, error, full):
    flag = "[error] " if error else ""
    return f"< result {flag}" + (text if full else oneline(clip(text, RESULT_CAP), RESULT_CAP + 40))


def claude_result(block, full):
    content = block.get("content")
    if isinstance(content, list):
        content = "\n".join(x.get("text", "") for x in content if isinstance(x, dict))
    return result_line(str(content or ""), block.get("is_error"), full)


def blocks(content):
    return [{"type": "text", "text": content}] if isinstance(content, str) else (content or [])


def render(rec, full=False):
    """One transcript record as text, or None if it carries nothing worth indexing."""
    kind, msg, ts = rec.get("type"), rec.get("message") or {}, stamp(rec.get("timestamp"))
    if kind not in ("user", "assistant"):
        return None
    if kind == "assistant":
        out = []
        for b in blocks(msg.get("content")):
            if b.get("type") == "text" and b["text"].strip():
                out.append(f"## CLAUDE {ts}\n" + (b["text"] if full else clip(b["text"], EVENT_CAP)))
            elif b.get("type") == "tool_use":
                out.append(tool_line(b.get("name"), b.get("input") or {}))
        return "\n".join(out) or None
    if rec.get("toolUseResult") is not None:
        out = [claude_result(b, full) for b in blocks(msg.get("content")) if b.get("type") == "tool_result"]
        return "\n".join(out) or None
    if rec.get("isCompactSummary"):
        return f"## COMPACTION {ts}"
    origin = (rec.get("origin") or {}).get("kind")
    text = "\n".join(b.get("text", "") for b in blocks(msg.get("content")) if b.get("type") == "text").strip()
    if origin == "task-notification":
        m = re.search(r"<summary>(.*?)</summary>", text, re.S)
        return f"## NOTE {ts} {oneline(m.group(1) if m else text, 300)}"
    label = {"human": "USER", "peer": "PEER", "coordinator": "PEER"}.get(origin)
    if origin is None and rec.get("isSidechain") and rec.get("parentUuid") is None:
        label = "PROMPT"
    return label and f"## {label} {ts}\n" + (text if full else clip(text, EVENT_CAP))


def records(path, start):
    """(byte offset after the record, record) for each complete line from start."""
    with open(path, "rb") as f:
        f.seek(start)
        off = start
        for raw in f:
            if not raw.endswith(b"\n"):
                break
            off += len(raw)
            try:
                yield off, json.loads(raw)
            except json.JSONDecodeError:
                continue


def role_of(path):
    """builder, advisor, headless or interactive: a session named "builder: …" or "advisor…" wins, then its kind.
    A subagent is "subagent: <its task description>"."""
    if path.parent.name == "subagents":
        meta = path.with_suffix(".meta.json")
        return "subagent: " + (json.loads(meta.read_text()).get("description", "") if meta.exists() else "")
    name, kind, entry = "", None, None
    with open(path, "rb") as f:
        for raw in f:
            if not raw.endswith(b"\n"):
                break
            need_meta = b"agent-name" in raw or b"custom-title" in raw
            need_kind = entry is None and (b'"user"' in raw or b'"assistant"' in raw)
            if not (need_meta or need_kind):
                continue
            try:
                r = json.loads(raw)
            except json.JSONDecodeError:
                continue
            t = r.get("type")
            if t in ("agent-name", "custom-title"):
                name = r.get("agentName") or r.get("customTitle") or name
            elif t in ("user", "assistant") and entry is None:
                kind, entry = r.get("sessionKind"), r.get("entrypoint")
    low = name.lower()
    if low.startswith("builder") or kind == "bg":
        return "builder"
    if low.startswith("advisor"):
        return "advisor"
    return "headless" if entry == "sdk-cli" else "interactive"


def claude_events(path, start, full=False):
    with open(path, "rb") as f:
        f.seek(start)
        off = start
        for raw in f:
            if not raw.endswith(b"\n"):
                break
            off += len(raw)
            if b'"user"' not in raw and b'"assistant"' not in raw:
                continue
            try:
                rec = json.loads(raw)
            except json.JSONDecodeError:
                continue
            yield off, rec.get("timestamp"), render(rec, full)


def iso(ms):
    return datetime.fromtimestamp(ms / 1000, timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.%f")[:-3] + "Z"


def webchat_events(path, start, full=False):
    """A claude.ai conversation export, one event per message."""
    for k, m in enumerate(json.loads(Path(path).read_text()).get("chat_messages", [])):
        if k >= start:
            who = "USER" if m.get("sender") == "human" else "CLAUDE"
            parts = [b.get("text", "") for b in m.get("content", []) if b.get("type") == "text"] or [m.get("text", "")]
            text = "\n".join(parts).strip()
            yield k + 1, m.get("created_at"), f"## {who} {stamp(m.get('created_at'))}\n" + (text if full else clip(text, EVENT_CAP))


def gpt_block(kind, ts, text=None, name=None, inp=None, output="", error=False, full=False):
    if kind == "tool":
        return tool_line(name, inp or {}) + "\n" + result_line(output, error, full)
    return f"## GPT {stamp(ts)}\n" + (text if full else clip(text, EVENT_CAP)) if (text or "").strip() else None


def connect(db):
    return sqlite3.connect(f"file:{db}?mode=ro", uri=True)


def is_v2(con):
    return con.execute("select 1 from sqlite_master where name = 'session_v2'").fetchone() is not None


def opencode_events(db, sid, start, full=False, con=None):
    """A GPT session in either of opencode's schemas: a row per step with its content (v2), or per message with parts."""
    ctx_mgr = contextlib.nullcontext(con) if con is not None else contextlib.closing(connect(db))
    with ctx_mgr as active_con:
        if is_v2(active_con):
            for row, ms, kind, data in active_con.execute("select rowid, time_created, type, data from session_message "
                                                          "where session_id = ? and rowid > ? order by rowid", (sid, start)):
                ts, d = iso(ms), json.loads(data)
                if kind == "assistant" and not d.get("time", {}).get("completed"):
                    return
                out = []
                if kind == "user":
                    out.append(f"## PROMPT {stamp(ts)}\n" + (d.get("text", "") if full else clip(d.get("text", ""), EVENT_CAP)))
                for b in d.get("content") or [] if kind == "assistant" else []:
                    st = b.get("state") or {}
                    if b.get("type") == "tool":
                        body = "\n".join(x.get("text", "") for x in st.get("content") or [] if isinstance(x, dict))
                        out.append(gpt_block("tool", ts, name=b.get("name"), inp=st.get("input"), output=body or str(st.get("error", "")),
                                             error=st.get("status") == "error", full=full))
                    elif b.get("type") == "text":
                        out.append(gpt_block("text", ts, text=b.get("text"), full=full))
                yield row, ts, "\n".join(filter(None, out)) or None
            return
        for row, mid, ms, data in active_con.execute("select rowid, id, time_created, data from message "
                                                     "where session_id = ? and rowid > ? order by rowid", (sid, start)):
            ts, role, out = iso(ms), json.loads(data).get("role"), []
            for (part,) in active_con.execute("select data from part where message_id = ? order by id", (mid,)):
                b = json.loads(part)
                st = b.get("state") or {}
                if b.get("type") == "tool":
                    out.append(gpt_block("tool", ts, name=b.get("tool"), inp=st.get("input"), output=str(st.get("output") or st.get("error") or ""),
                                         error=st.get("status") == "error", full=full))
                elif b.get("type") == "text" and role == "assistant":
                    out.append(gpt_block("text", ts, text=b.get("text"), full=full))
                elif b.get("type") == "text":
                    out.append(f"## PROMPT {stamp(ts)}\n" + (b.get("text", "") if full else clip(b.get("text", ""), EVENT_CAP)))
            yield row, ts, "\n".join(filter(None, out)) or None


def varint(buf, i):
    n = shift = 0
    while True:
        c = buf[i]
        i += 1
        n |= (c & 127) << shift
        shift += 7
        if c < 128:
            return n, i


def fields(buf):
    """The (field, value) pairs of a protobuf message: ints for varints, bytes for the rest. Raises on malformed input."""
    out, i = [], 0
    while i < len(buf):
        key, i = varint(buf, i)
        wire = key & 7
        if wire == 0:
            v, i = varint(buf, i)
        elif wire == 2:
            n, i = varint(buf, i)
            v, i = buf[i : i + n], i + n
        elif wire in (1, 5):
            n = 8 if wire == 1 else 4
            v, i = buf[i : i + n], i + n
        else:
            raise ValueError("wire type")
        out.append((key >> 3, v))
    return out


def _pb_pick(buf, wanted):
    """Single-pass protobuf scan capturing the first value for each field in `wanted` without slicing skipped bytes."""
    found = {}
    i, length, need = 0, len(buf), len(wanted)
    while i < length:
        key, i = varint(buf, i)
        field_num, wire = key >> 3, key & 7
        if wire == 0:
            v, i = varint(buf, i)
        elif wire == 2:
            n, i = varint(buf, i)
            if field_num in wanted and field_num not in found:
                v = buf[i : i + n]
            else:
                v = None
            i += n
        elif wire in (1, 5):
            n = 8 if wire == 1 else 4
            if field_num in wanted and field_num not in found:
                v = buf[i : i + n]
            else:
                v = None
            i += n
        else:
            raise ValueError("wire type")
        if field_num in wanted and field_num not in found:
            found[field_num] = v
            if len(found) == need:
                break
    return found


def _pb_get(buf, *path, default=b""):
    """Single-field skip scan along nested protobuf field numbers."""
    for f in path:
        if not isinstance(buf, (bytes, bytearray, memoryview)):
            return default
        i, length, matched = 0, len(buf), False
        try:
            while i < length:
                key, i = varint(buf, i)
                field_num, wire = key >> 3, key & 7
                if wire == 0:
                    v, i = varint(buf, i)
                elif wire == 2:
                    n, i = varint(buf, i)
                    if field_num == f:
                        buf, matched = buf[i : i + n], True
                        break
                    i += n
                    continue
                elif wire in (1, 5):
                    n = 8 if wire == 1 else 4
                    if field_num == f:
                        buf, matched = buf[i : i + n], True
                        break
                    i += n
                    continue
                else:
                    return default
                if field_num == f:
                    buf, matched = v, True
                    break
        except (ValueError, IndexError):
            return default
        if not matched:
            return default
    return buf


def pb(buf, *path, default=b""):
    """The first value at a path of field numbers through nested protobuf messages, or the default."""
    return _pb_get(buf, *path, default=default)


def text_of(b):
    return b.decode("utf-8", "replace") if isinstance(b, bytes) else ""


def parse_dir_map(path):
    if not path.exists():
        return []
    out = []
    for raw in path.read_text().splitlines():
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        parts = line.rsplit(None, 1)
        if len(parts) == 2:
            out.append(parts)
    return out


def agy_events(db, start, full=False):
    """A Gemini session run through the Antigravity CLI: a row per step whose payload is a protobuf message with the step type
    at field 1. Decoded: 14 (the user's prompt), 15 (the model's reply), 132 (a tool call: name and JSON arguments at 5.4,
    result at 140.2.1, failure at 31.2), 17 (an error), 101 (a parent agent's message). Skipped: checkpoint summaries (23),
    the model's thinking, tool results beyond text, and unknown types."""
    cap = (lambda t: t) if full else (lambda t: clip(t, EVENT_CAP))
    with contextlib.closing(connect(db)) as con:
        for idx, status, payload in con.execute("select idx, status, step_payload from steps where idx >= ? order by idx", (start,)):
            if status < 3:
                return
            try:
                top = _pb_pick(payload, {1, 5})
            except (ValueError, IndexError, TypeError):
                top = {}
            f5 = top.get(5)
            f5_1 = _pb_get(f5, 1, default=None) if isinstance(f5, (bytes, bytearray, memoryview)) else None
            ts_fields = _pb_pick(f5_1, {1, 2}) if isinstance(f5_1, (bytes, bytearray, memoryview)) else {}
            sec = ts_fields.get(1)
            if isinstance(sec, int) and sec > 0:
                ns = ts_fields.get(2, 0)
                ts = iso(sec * 1000 + (ns if isinstance(ns, int) else 0) // 1_000_000)
            else:
                ts = None
            kind, out = top.get(1, 0), None
            if kind == 14:
                out = f"## PROMPT {stamp(ts)}\n" + cap(text_of(_pb_get(payload, 19, 2)))
            elif kind == 15:
                f20 = _pb_get(payload, 20, default=b"")
                f20_fields = _pb_pick(f20, {1, 8}) if f20 else {}
                reply = text_of(f20_fields.get(1) or f20_fields.get(8, b""))
                out = f"## GEMINI {stamp(ts)}\n" + cap(reply) if reply.strip() else None
            elif kind == 101:
                f114 = _pb_get(payload, 114, default=b"")
                f114_fields = _pb_pick(f114, {1, 2}) if f114 else {}
                msg = (_pb_get(f114_fields.get(2, b""), 10, 1) if 2 in f114_fields else b"") or f114_fields.get(1, b"")
                out = f"## PEER {stamp(ts)}\n" + cap(text_of(msg))
            elif kind == 17:
                out = f"## GEMINI {stamp(ts)}\n" + result_line(text_of(_pb_get(payload, 24, 3, 2)), True, full)
            elif kind == 132:
                f5_fields = _pb_pick(f5, {4}) if isinstance(f5, (bytes, bytearray, memoryview)) else {}
                call = f5_fields.get(4, b"")
                call_fields = _pb_pick(call, {2, 3}) if isinstance(call, (bytes, bytearray, memoryview)) else {}
                try:
                    args = json.loads(text_of(call_fields.get(3, b"")))
                except ValueError:
                    args = {}
                rest = _pb_pick(payload, {31, 140})
                err = text_of(_pb_get(rest.get(31, b""), 2)) if 31 in rest else ""
                res = "" if err else (text_of(_pb_get(rest.get(140, b""), 2, 1)) if 140 in rest else "")
                out = (tool_line(text_of(call_fields.get(2, b"")), args if isinstance(args, dict) else {}) + "\n"
                       + result_line(err or res, bool(err), full))
            yield idx + 1, ts, out


def _scan_agy_files():
    """Group AGY directory entries by `<stem>.db` in one scandir pass: {db_name: (max_mtime, sig)}."""
    grouped = {}
    if not AGY.is_dir():
        return grouped
    with os.scandir(AGY) as it:
        for entry in it:
            name = entry.name
            idx = name.find(".db")
            if idx < 0:
                continue
            db_name = name[: idx + 3]
            if not db_name.endswith(".db"):
                continue
            st = entry.stat()
            info = grouped.get(db_name)
            part = (name, st.st_size, st.st_mtime_ns)
            if info is None:
                grouped[db_name] = [st.st_mtime, [part]]
            else:
                if st.st_mtime > info[0]:
                    info[0] = st.st_mtime
                info[1].append(part)
    for db_name, info in grouped.items():
        info[1].sort()
        info[1] = [list(x) for x in info[1]]
    return {k: (v[0], v[1]) for k, v in grouped.items()}


def agy_sessions(p):
    """(src, role, session, done, cache_update) of each Antigravity conversation whose workspace matches a glob of `agy-dirs`
    (lines of `<directory glob> <role>`), subdirectories included. A conversation is done once its files have idled."""
    dirs = parse_dir_map(p.dir / "agy-dirs")
    if not dirs:
        return
    cache = p.state.setdefault("agy_cache", {})
    grouped = _scan_agy_files()
    now = time.time()
    for db_name in sorted(grouped):
        mtime, sig = grouped[db_name]
        db = AGY / db_name
        src = f"agy:{db}"
        done = now - mtime > IDLE
        cached = cache.get(src)
        sig_match = cached is not None and cached[0] == sig
        if sig_match:
            directory = cached[1]
        else:
            try:
                with contextlib.closing(connect(db)) as con:
                    meta = con.execute("select data from trajectory_metadata_blob").fetchone()
            except (sqlite3.Error, OSError) as e:
                print(f"ctx: skipping {db}: {e}", file=sys.stderr)
                continue
            directory = text_of(_pb_get(meta[0], 1, 1)).removeprefix("file://") if meta else ""
        role = next((r for d, r in dirs if fnmatch(directory, d) or fnmatch(directory, d + "/*")), None)
        if sig_match and len(cached) >= 4 and cached[2] == role and cached[3] == done:
            continue
        if role:
            yield src, role, db.stem, done, [sig, directory, role, done]
        else:
            cache[src] = [sig, directory, None, done]


def events_of(src, start, full=False):
    if src.startswith("agy:"):
        return agy_events(src[4:], start, full)
    if src.startswith("opencode:"):
        _, db, sid = src.split(":", 2)
        return opencode_events(db, sid, start, full)
    return (webchat_events if src.endswith(".json") else claude_events)(src, start, full)


def opencode_sessions(p):
    """(src, role, sid, done, events_factory, cache_update) of each session in a directory that `opencode-dirs` assigns."""
    dirs = parse_dir_map(p.dir / "opencode-dirs")
    if not dirs:
        return
    cache = p.state.setdefault("opencode_cache", {})
    now = time.time()
    for db in sorted(OPENCODE.glob("opencode*.db")):
        matches = []
        try:
            with contextlib.closing(connect(db)) as con:
                v2 = is_v2(con)
                rows = con.execute(f"select id, directory, time_updated from {'session_v2' if v2 else 'session'}").fetchall()
                for sid, directory, updated in rows:
                    role = next((r for d, r in dirs if directory == d or directory.startswith(d + "/")), None)
                    if not role:
                        continue
                    src = f"opencode:{db}:{sid}"
                    last = v2 and con.execute("select type from session_message where session_id = ? order by rowid desc limit 1", (sid,)).fetchone()
                    done = bool((last and last[0] == "idle") or now - updated / 1000 > IDLE)
                    cached = cache.get(src)
                    if cached is not None and cached == [updated, done]:
                        continue
                    matches.append((src, role, sid, done, [updated, done]))
                for src, role, sid, done, cu in matches:
                    start = p.state.get(src, 0)
                    yield src, role, sid, done, list(opencode_events(str(db), sid, start, con=con)), cu
        except (sqlite3.Error, OSError) as e:
            print(f"ctx: skipping {db}: {e}", file=sys.stderr)
            continue


def chunk(events, start, ended):
    """Finalized chunks of (position after, timestamp, text or None) events, and the position they reach."""
    out, cur, size, t0, t1, c0, prev = [], [], 0, None, None, start, start

    def cut():
        nonlocal cur, size, t0, c0
        out.append({"t0": t0, "t1": t1, "off": [c0, prev], "text": "\n".join(cur)})
        cur, size, t0, c0 = [], 0, None, prev

    for pos, ts, text in events:
        if text is not None:
            if cur and (size + len(text) > HARD or (size >= SOFT and text.startswith("## USER"))):
                cut()
            cur.append(text)
            size += len(text) + 1
            t0 = t0 or ts
            t1 = ts or t1
        prev = pos
    if cur and (size >= SOFT or ended):
        cut()
    return out, c0 if cur else prev


def index(p, ended):
    """Append every newly finalized chunk, ordered by end time; tiny one-off sessions are skipped."""
    new = []

    def take(src, session, role, done, events=None):
        start = p.state.get(src, 0)
        ev = events if events is not None else events_of(src, start)
        chunks, reached = chunk(ev, start, done)
        if start == 0 and done and sum(len(c["text"]) for c in chunks) < 2_000:
            chunks = []
        who = role() if chunks and callable(role) else role
        for c in chunks:
            c.update(session=session, role=who, src=src)
        new.extend(chunks)
        p.state[src] = reached

    for path in sorted([*p.src.glob("*.jsonl"), *p.src.glob("*/subagents/*.jsonl")]):
        src, st = str(path), path.stat()
        if st.st_size > p.state.get(src, 0):
            take(src, path.stem, lambda path=path: role_of(path), src in ended or time.time() - st.st_mtime > IDLE)
    done_imports = p.state.setdefault("imports_done", {})
    for path in sorted((p.dir / "imports").glob("*.json")):
        src, st = str(path), path.stat()
        sig = [st.st_mtime_ns, st.st_size]
        if done_imports.get(src) != sig:
            take(src, path.stem, "webchat", True)
            done_imports[src] = sig
    opencode_cache = p.state.setdefault("opencode_cache", {})
    for src, role, sid, done, events, cu in opencode_sessions(p):
        take(src, sid, role, done, events=events)
        opencode_cache[src] = cu
    agy_cache = p.state.setdefault("agy_cache", {})
    for src, role, sid, done, cu in agy_sessions(p):
        take(src, sid, role, done)
        agy_cache[src] = cu
    new.sort(key=lambda c: c["t1"] or "")
    p.append_chunks(new)
    p.save_state()
    return len(new)


# ── Summaries ──────────────────────────────────────────────────


def extract_json_object(reply):
    decoder = json.JSONDecoder()
    pos = reply.find("{")
    while pos != -1:
        try:
            obj, _ = decoder.raw_decode(reply, pos)
            if isinstance(obj, dict):
                return obj
        except ValueError:
            pass
        pos = reply.find("{", pos + 1)
    raise ValueError("no JSON object found in model reply")


def ask(model, system, body, tries=2):
    env = dict(os.environ, CTX_SUMMARIZER="1")
    r = subprocess.run(
        ["claude", "--print", "--model", model, "--system-prompt", system, "--tools", "", "--setting-sources", "",
         "--no-session-persistence", "--output-format", "json"],
        input=body, capture_output=True, text=True, env=env, cwd=DATA, timeout=900)
    if r.returncode:
        raise RuntimeError(f"claude exited {r.returncode}: {r.stderr.strip()[:300]}")
    reply = json.loads(r.stdout)["result"]
    try:
        return extract_json_object(reply)
    except ValueError:
        if tries == 1:
            raise
        return ask(model, system, body, tries - 1)


def batches(items, size_of):
    cur, size = [], 0
    for it in items:
        if cur and size + size_of(it) > BATCH:
            yield cur
            cur, size = [], 0
        cur.append(it)
        size += size_of(it)
    if cur:
        yield cur


def header(c):
    return f"{c['role']} {c['session'][:8]} {stamp(c['t0'])} → {stamp(c['t1'])[5:]}"


def leaf_job(model, group):
    body = "\n".join(f'<chunk id="{c["i"]}" session="{header(c)}">\n{c["text"]}\n</chunk>' for c in group)
    got = ask(model, LEAF_PROMPT, body)
    return {(0, c["i"]): capped(str(got[k])) for c in group if (k := str(c["i"])) in got and got[k] is not None}


def merge_job(model, level, group, nodes):
    body = "\n".join(
        f'<pair id="{i}">\n<a>{nodes[(level - 1, 2 * i)]}</a>\n<b>{nodes[(level - 1, 2 * i + 1)]}</b>\n</pair>' for i in group)
    got = ask(model, MERGE_PROMPT, body)
    return {(level, i): capped(str(got[k])) for i in group if (k := str(i)) in got and got[k] is not None}


def capped(s):
    s = s.strip()
    return s if len(s) <= SUMMARY_CAP else s[: SUMMARY_CAP - 1] + "…"


def summarize(p, model, jobs):
    """Build every missing leaf summary, then every buildable merge, level by level."""
    with concurrent.futures.ThreadPoolExecutor(jobs) as pool:
        todo = [c for c in p.chunks if (0, c["i"]) not in p.nodes]
        run(pool, [lambda g=g: leaf_job(model, g) for g in batches(todo, lambda c: len(c["text"]))], p)
        level = 1
        while (len(p.chunks) >> level) > 0:
            snapshot = dict(p.nodes)
            ready = [i for i in range(len(p.chunks) >> level)
                     if (level, i) not in snapshot and (level - 1, 2 * i) in snapshot and (level - 1, 2 * i + 1) in snapshot]
            size = lambda i, sn=snapshot: len(sn[(level - 1, 2 * i)]) + len(sn[(level - 1, 2 * i + 1)])
            run(pool, [lambda g=g, lv=level, sn=snapshot: merge_job(model, lv, g, sn) for g in batches(ready, size)], p)
            level += 1


def run(pool, calls, p):
    for fut in concurrent.futures.as_completed([pool.submit(c) for c in calls]):
        try:
            p.append_nodes(fut.result())
        except Exception as e:
            print(f"ctx: a summary batch failed, retried next sync: {e}", file=sys.stderr)


# ── Views ──────────────────────────────────────────────────────


def span(l, i):
    return i << l, 1 << l


def ref(l, i):
    s, n = span(l, i)
    return f"{s}+{n}"


def parse_ref(s):
    start, _, n = s.partition("+")
    start, n = int(start), int(n or 1)
    l = n.bit_length() - 1
    if n != 1 << l or start % n:
        sys.exit(f"ctx: {s} is not a node: the length must be a power of two dividing the start")
    return l, start >> l


def _node_roles(p, l, i, cache):
    key = (l, i)
    got = cache.get(key)
    if got is not None:
        return got
    if l == 0:
        s = i
        got = frozenset((p.chunks[s]["role"],)) if s < len(p.chunks) else frozenset()
    else:
        s, n = span(l, i)
        if s >= len(p.chunks):
            got = frozenset()
        else:
            got = _node_roles(p, l - 1, 2 * i, cache) | _node_roles(p, l - 1, 2 * i + 1, cache)
    cache[key] = got
    return got


def line(p, l, i, roles_cache=None):
    s, n = span(l, i)
    a, b = p.chunks[s], p.chunks[min(s + n, len(p.chunks)) - 1]
    if roles_cache is not None:
        roles = sorted(_node_roles(p, l, i, roles_cache))
    else:
        roles = sorted({c["role"] for c in p.chunks[s : s + n]})
    head = f"[{ref(l, i)}] {stamp(a['t0'])} → {stamp(b['t1'])} {','.join(roles)}"
    if l == 0:
        head += f" {a['session'][:8]}"
    text = p.nodes.get((l, i))
    return f"{head}\n" + (text or f"(not summarized yet: {len(a['text'])} bytes; zoom to read)")


def cover(p, l, i):
    """The coarsest built nodes covering node (l, i)."""
    if (l, i) in p.nodes or l == 0:
        return [(l, i)]
    return cover(p, l - 1, 2 * i) + cover(p, l - 1, 2 * i + 1)


def roots(count):
    out, start = [], 0
    for l in range(count.bit_length() - 1, -1, -1):
        if count >> l & 1:
            out.append((l, start >> l))
            start += 1 << l
    return out


def view(p, budget):
    """Expand first the node nearest the end in units of its own size, as uniichat merges, so detail fades with age."""
    n_chunks = len(p.chunks)
    frontier = [n for r in roots(n_chunks) for n in cover(p, *r)]
    roles_cache = {}
    len_cache = {}

    def node_cost(n):
        c = len_cache.get(n)
        if c is None:
            c = len(line(p, *n, roles_cache=roles_cache)) + 1
            len_cache[n] = c
        return c

    total = sum(node_cost(n) for n in frontier)
    # Linked frontier via parallel dicts/arrays keyed by unique node tuple (l, i):
    # each expansion replaces node `n` in-place with its two children, preserving exact priority order.
    nxt = {}
    prv = {}
    head = frontier[0] if frontier else None
    for idx, node in enumerate(frontier):
        prv[node] = frontier[idx - 1] if idx > 0 else None
        nxt[node] = frontier[idx + 1] if idx + 1 < len(frontier) else None

    def priority(node):
        l, i = node
        return ((n_chunks - ((i + 1) << l)) / (1 << l), -l, i << l)

    heap = []
    for node in frontier:
        l, i = node
        if l and (l - 1, 2 * i) in p.nodes and (l - 1, 2 * i + 1) in p.nodes:
            heapq.heappush(heap, (priority(node), node))

    while heap:
        _, node = heapq.heappop(heap)
        if node not in nxt:
            continue
        l, i = node
        kids = [(l - 1, 2 * i), (l - 1, 2 * i + 1)]
        grow = node_cost(kids[0]) + node_cost(kids[1]) - node_cost(node)
        if total + grow > budget:
            continue
        total += grow
        before = prv.pop(node)
        after = nxt.pop(node)
        k0, k1 = kids
        if before is None:
            head = k0
        else:
            nxt[before] = k0
        prv[k0], nxt[k0] = before, k1
        prv[k1], nxt[k1] = k0, after
        if after is not None:
            prv[after] = k1
        for k in kids:
            kl, ki = k
            if kl and (kl - 1, 2 * ki) in p.nodes and (kl - 1, 2 * ki + 1) in p.nodes:
                heapq.heappush(heap, (priority(k), k))

    out = []
    cur = head
    while cur is not None:
        out.append(cur)
        cur = nxt[cur]
    return out


# ── Commands ───────────────────────────────────────────────────


def slug_of(cwd):
    return re.sub(r"[^A-Za-z0-9]", "-", str(cwd))


def cmd_sync(p, args):
    p.dir.mkdir(parents=True, exist_ok=True)
    (p.dir / "imports").mkdir(exist_ok=True)
    with open(p.dir / "lock", "w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        p.load()
        n = index(p, set(args.ended or []))
        print(f"ctx: {n} new chunks, {len(p.chunks)} in all")
        if not args.index_only:
            summarize(p, args.model, args.jobs)
            missing = sum((0, c["i"]) not in p.nodes for c in p.chunks)
            print(f"ctx: {len(p.nodes)} summaries; {missing} chunks not yet summarized")


def cmd_view(p, args):
    p.load()
    print("Retrieval aid over raw transcripts, not current state or decision authority: summaries may be wrong, "
          "so zoom to the raw text before relying on one. `ctx zoom <ref>` expands a node; a leaf shows its transcript.")
    print(f"{len(p.chunks)} leaves through {stamp(p.chunks[-1]['t1']) if p.chunks else '-'}.\n")
    for n in view(p, args.budget):
        print(line(p, *n) + "\n")


def _read_chunk_slice(p, start, count):
    if not p.chunks_path.exists():
        return []
    with open(p.chunks_path) as f:
        return [json.loads(raw) for raw in itertools.islice(f, start, start + count)]


def cmd_zoom(p, args):
    l, i = parse_ref(args.ref)
    s, n = span(l, i)
    if l > 0:
        p.load_nodes()
        slice_chunks = _read_chunk_slice(p, s, n)
        if not slice_chunks:
            sys.exit(f"ctx: no node {args.ref}")
        p.chunks = [None] * s + slice_chunks
        for k in (2 * i, 2 * i + 1):
            if span(l - 1, k)[0] < len(p.chunks):
                print(line(p, l - 1, k) + "\n")
        return
    found = _read_chunk_slice(p, i, 1)
    if not found:
        sys.exit(f"ctx: no node {args.ref}")
    c = found[0]
    print(f"[{args.ref}] {header(c)} {c['src']}\n")
    if args.full:
        a, b = c["off"]
        for pos, _, text in events_of(c["src"], a, True):
            if pos > b:
                break
            if text:
                print(text)
    else:
        print(c["text"])


def cmd_grep(p, args):
    if not p.chunks_path.exists():
        return
    rx = re.compile(args.regex, re.I)
    rx_any = re.compile(args.regex, re.I | re.M)
    with open(p.chunks_path) as f:
        for raw in f:
            c = json.loads(raw)
            text = c["text"]
            if not rx_any.search(text):
                continue
            hits = [l for l in text.splitlines() if rx.search(l)]
            if hits:
                print(f"[{c['i']}+1] {header(c)}")
                for h in hits[: args.max]:
                    print("   " + oneline(h, 240))


def cmd_hook(_, args):
    """SessionEnd: sync the session's project in the background if ctx tracks it."""
    if os.environ.get("CTX_SUMMARIZER"):
        return
    raw = sys.stdin.read().strip()
    if not raw:
        return
    try:
        event = json.loads(raw)
    except ValueError:
        return
    if not isinstance(event, dict):
        return
    raw_path = event.get("transcript_path")
    if not raw_path or not isinstance(raw_path, str):
        return
    path = Path(raw_path)
    p = Project(path.parent.name)
    if p.exists():
        with open(p.dir / "sync.log", "a") as log:
            subprocess.Popen([sys.argv[0], f"--project={p.slug}", "sync", "--ended", str(path)],
                             stdin=subprocess.DEVNULL, stdout=log, stderr=log, start_new_session=True)


def main():
    ap = argparse.ArgumentParser(prog="ctx", description=__doc__)
    ap.add_argument("--project", help="a ~/.claude/projects directory name (default: the current directory's)")
    sub = ap.add_subparsers(dest="cmd", required=True)
    s = sub.add_parser("sync", help="index new transcript text, then summarize")
    s.add_argument("--ended", action="append", help="a transcript whose session ended (its tail is final)")
    s.add_argument("--index-only", action="store_true")
    s.add_argument("--model", default="haiku")
    s.add_argument("--jobs", type=int, default=4)
    v = sub.add_parser("view", help="the whole history at a fixed size, recent parts finer")
    v.add_argument("--budget", type=int, default=48_000)
    z = sub.add_parser("zoom", help="a node's two children, or a leaf's transcript text")
    z.add_argument("ref")
    z.add_argument("--full", action="store_true", help="a leaf's records with tool output in full")
    g = sub.add_parser("grep", help="leaves whose text matches a regex")
    g.add_argument("regex")
    g.add_argument("--max", type=int, default=5)
    sub.add_parser("hook", help="the SessionEnd hook")
    args = ap.parse_args()
    p = Project(args.project or slug_of(Path.cwd()))
    if args.cmd not in ("sync", "hook") and not p.exists():
        sys.exit(f"ctx: {p.slug} is not tracked; run `ctx sync` there first")
    {"sync": cmd_sync, "view": cmd_view, "zoom": cmd_zoom, "grep": cmd_grep, "hook": cmd_hook}[args.cmd](p, args)


if __name__ == "__main__":
    main()
