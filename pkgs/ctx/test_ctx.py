import contextlib
import io
import json
import os
import random
import re
import sqlite3
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

import ctx


def _varint_bytes(n):
    out = bytearray()
    while True:
        b = n & 0x7F
        n >>= 7
        if n:
            out.append(b | 0x80)
        else:
            out.append(b)
            return bytes(out)


def _pb_field(num, value):
    if isinstance(value, int):
        return _varint_bytes(num << 3) + _varint_bytes(value)
    return _varint_bytes((num << 3) | 2) + _varint_bytes(len(value)) + value


def record(minute, text, kind="human"):
    return json.dumps({"type": "user", "timestamp": f"2026-01-01T00:{minute:02d}:00Z", "origin": {"kind": kind},
                       "message": {"content": text}}) + "\n"


@contextlib.contextmanager
def project(records):
    """A tracked project with one Claude session on disk."""
    with tempfile.TemporaryDirectory() as tmp, patch.object(ctx, "DATA", Path(tmp) / "data"), \
            patch.object(ctx, "PROJECTS", Path(tmp) / "projects"):
        source = ctx.PROJECTS / "demo" / "session.jsonl"
        source.parent.mkdir(parents=True)
        source.write_text("".join(records), newline="")
        yield source


def sync(source, ended=True):
    p = ctx.Project("demo")
    with patch("sys.stdout", io.StringIO()):
        ctx.cmd_sync(p, SimpleNamespace(ended=[str(source)] if ended else [], index_only=True))
    return p


class CtxTest(unittest.TestCase):
    def test_protobuf_fields_are_found_and_malformed_messages_are_not(self):
        nested = _pb_field(1, 1700000000) + _pb_field(2, 500_000_000)
        msg = _pb_field(1, 14) + _pb_field(5, _pb_field(1, nested)) + bytes([(3 << 3) | 5]) + b"\x01\x02\x03\x04"
        self.assertEqual([k for k, _ in ctx.fields(msg)], [1, 5, 3])
        self.assertEqual(ctx.pb(msg, 5, 1, 2), 500_000_000)
        self.assertEqual(ctx.pb(msg, 3), b"\x01\x02\x03\x04")
        self.assertIsNone(ctx.pb(msg, 99, default=None))
        self.assertIsNone(ctx.pb(msg, 1, 1, default=None))
        for cut in range(1, len(msg)):
            with contextlib.suppress(ValueError, IndexError):
                list(ctx.fields(msg[:cut]))
        with self.assertRaises(ValueError):
            list(ctx.fields(msg[:-1]))

    def test_chunks_tile_the_events_however_a_session_is_read(self):
        rng = random.Random(1)
        for _ in range(300):
            events = [(k + 1, f"t{k}", rng.choice([None, "x" * rng.randrange(40_000), "## USER hi"])) for k in range(rng.randrange(30))]
            for ended in (False, True):
                chunks, reached = ctx.chunk(events, 0, ended)
                edges = [0] + [c["off"][1] for c in chunks]
                self.assertEqual([c["off"][0] for c in chunks], edges[:-1])
                kept = [t for pos, _, t in events if t is not None and pos <= edges[-1]]
                self.assertEqual("\n".join(c["text"] for c in chunks), "\n".join(kept))
                again, _ = ctx.chunk([e for e in events if e[0] > reached], reached, True)
                self.assertEqual(chunks + again, ctx.chunk(events, 0, True)[0])

    def test_refs_and_views_partition_the_leaves(self):
        for l in range(6):
            for i in range(9):
                self.assertEqual(ctx.parse_ref(ctx.ref(l, i)), (l, i))
        for bad in ("", "abc", "-1", "+2", "5+0", "3+x", "2+4", "0+3", "1+1+1", "-1+1"):
            with self.assertRaises(SystemExit, msg=bad):
                ctx.parse_ref(bad)

        rng = random.Random(2)
        for count in range(70):
            p = ctx.Project("demo")
            p.chunks = [{"t0": "", "t1": "", "role": "builder", "session": "s", "text": ""} for _ in range(count)]
            p.nodes = {(0, i): "leaf" for i in range(count) if rng.random() < 0.95}
            for l in range(1, 7):
                p.nodes |= {(l, i): "node" * l for i in range(count >> l)
                            if (l - 1, 2 * i) in p.nodes and (l - 1, 2 * i + 1) in p.nodes and rng.random() < 0.95}
            cost = lambda nodes: sum(len(ctx.line(p, *n)) + 1 for n in nodes)
            coarsest = ctx.view(p, 0)
            for budget in (0, 300, 1_000, 10**6):
                nodes = ctx.view(p, budget)
                self.assertEqual([s + k for s, n in (ctx.span(*n) for n in nodes) for k in range(n)], list(range(count)))
                self.assertLessEqual(cost(nodes), max(budget, cost(coarsest)))

    def test_a_tight_view_keeps_detail_where_the_history_is_newest(self):
        p = ctx.Project("demo")
        p.chunks = [{"t0": "", "t1": "", "role": "builder", "session": "s", "text": ""} for _ in range(4)]
        p.nodes = {(l, i): "text" for l in range(3) for i in range(4 >> l)}
        newest = [(1, 0), (0, 2), (0, 3)]
        self.assertEqual(ctx.view(p, sum(len(ctx.line(p, *n)) + 1 for n in newest)), newest)

    def test_a_sync_killed_anywhere_loses_and_repeats_nothing(self):
        texts = [f"message {i} " + "x" * 9_000 for i in range(12)]
        with project(record(i, t) for i, t in enumerate(texts)) as source:
            whole = [c["text"] for c in sync(source).chunks]
        for kept in (0, 1, 5_000, 20_000, None):
            with project(record(i, t) for i, t in enumerate(texts)) as source:
                with patch.object(ctx.Project, "save_state", side_effect=KeyboardInterrupt), self.assertRaises(KeyboardInterrupt):
                    sync(source)
                log = ctx.Project("demo").chunk_log.path
                log.write_bytes(log.read_bytes()[:kept])
                p = sync(source)
                self.assertEqual([c["text"] for c in p.chunks], whole)
                self.assertEqual([c["i"] for c in ctx.Project("demo").chunk_log.read()], list(range(len(whole))))

    def test_a_session_is_indexed_once_and_its_tail_when_it_ends(self):
        with project(record(i, "x" * 5_900) for i in range(4)) as source:
            self.assertEqual(len(sync(source, ended=False).chunks), 1)
            self.assertEqual(len(sync(source, ended=False).chunks), 1)
            self.assertEqual(len(sync(source).chunks), 2)
            self.assertEqual(len(sync(source).chunks), 2)

    def test_grep_finds_exactly_the_lines_that_match(self):
        with project([record(0, "one error\r\ntwo\nfoo\r\n" + "x" * 3_000)]) as source:
            p = sync(source)
            for regex in ("error$", "^foo$", "^two", "absent"):
                expected = [l for l in p.chunks[0]["text"].splitlines() if re.search(regex, l)]
                out = io.StringIO()
                with patch("sys.stdout", out):
                    ctx.cmd_grep(p, SimpleNamespace(regex=regex, max=5))
                self.assertEqual([l.strip() for l in out.getvalue().splitlines()[1:]], expected)

    def test_extract_json_object_and_parse_dir_map(self):
        reply = 'Here is {not json} and then {"0": "summary text", "1": "more"} tail {ignored'
        self.assertEqual(ctx.extract_json_object(reply), {"0": "summary text", "1": "more"})
        with self.assertRaises(ValueError):
            ctx.extract_json_object("no braces here")

        with tempfile.TemporaryDirectory() as tmp:
            cfg = Path(tmp) / "agy-dirs"
            cfg.write_text("# comment\n\n/home/u/with spaces/proj* advisor\nbadline\n/opt/repo builder\n")
            self.assertEqual(
                ctx.parse_dir_map(cfg),
                [["/home/u/with spaces/proj*", "advisor"], ["/opt/repo", "builder"]],
            )

    def test_agy_events_missing_timestamp_and_pending_status(self):
        with tempfile.TemporaryDirectory() as tmp:
            db = Path(tmp) / "conv.db"
            con = sqlite3.connect(db)
            con.execute("CREATE TABLE steps (idx INTEGER, status INTEGER, step_payload BLOB)")
            prompt_no_ts = _pb_field(1, 14) + _pb_field(19, _pb_field(2, b"hello"))
            ts_nested = _pb_field(5, _pb_field(1, _pb_field(1, 1_700_000_000)))
            reply_with_ts = _pb_field(1, 15) + ts_nested + _pb_field(20, _pb_field(1, b"world"))
            pending = _pb_field(1, 15) + ts_nested + _pb_field(20, _pb_field(1, b"unsettled"))
            con.executemany(
                "INSERT INTO steps VALUES (?, ?, ?)",
                [(0, 3, prompt_no_ts), (1, 3, reply_with_ts), (2, 1, pending)],
            )
            con.commit()
            con.close()

            events = list(ctx.agy_events(str(db), 0))
            self.assertEqual(len(events), 2)
            self.assertIsNone(events[0][1])
            self.assertTrue(events[0][2].startswith("## PROMPT ?\nhello"))
            self.assertEqual(events[1][1], ctx.iso(1_700_000_000_000))
            self.assertIn("world", events[1][2])

    def test_role_of_byte_prefilter_and_claude_events_skip(self):
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "sess.jsonl"
            lines = [
                {"type": "progress", "data": "noise"},
                {"type": "user", "timestamp": "2026-01-01T00:00:00Z", "origin": {"kind": "human"},
                 "sessionKind": "interactive", "entrypoint": "cli",
                 "message": {"content": [{"type": "text", "text": "hello"}]}},
                {"type": "agent-name", "agentName": "advisor: main"},
                {"type": "system", "timestamp": "2026-01-01T00:01:00Z"},
            ]
            p.write_text("\n".join(json.dumps(x) for x in lines) + "\n")
            self.assertEqual(ctx.role_of(p), "advisor")
            evs = list(ctx.claude_events(p, 0))
            self.assertEqual(len(evs), 1)
            self.assertIn("## USER", evs[0][2])

            p2 = Path(tmp) / "bg.jsonl"
            p2.write_text(json.dumps(lines[1] | {"sessionKind": "bg"}) + "\n")
            self.assertEqual(ctx.role_of(p2), "builder")

    def test_an_agy_session_is_reread_only_when_its_role_or_idleness_changes(self):
        with tempfile.TemporaryDirectory() as tmp:
            db = Path(tmp) / "abc.db"
            with contextlib.closing(sqlite3.connect(db)) as con, con:
                con.execute("CREATE TABLE trajectory_metadata_blob (data BLOB)")
                con.execute("INSERT INTO trajectory_metadata_blob VALUES (?)", (_pb_field(1, _pb_field(1, b"file:///repo/proj")),))
            p = ctx.Project("demo")
            p.dir, p.seen = Path(tmp), {}
            written = os.stat(db).st_mtime

            def look(dirs, age):
                (p.dir / "agy-dirs").write_text(dirs)
                with patch.object(ctx, "AGY", Path(tmp)), patch("time.time", return_value=written + age):
                    [(src, _, role, done, signature)] = ctx.agy_sessions(p)
                changed = p.seen.get(src) != signature
                p.seen[src] = signature
                return role, done, changed

            self.assertEqual(look("/repo/proj builder", 10), ("builder", False, True))
            with patch.object(ctx, "connect", side_effect=AssertionError("the directory is already known")):
                self.assertEqual(look("/repo/proj builder", 20), ("builder", False, False))
                self.assertEqual(look("/repo/* advisor", 20), ("advisor", False, True))
                self.assertEqual(look("/repo/* advisor", ctx.IDLE + 1), ("advisor", True, True))
                self.assertEqual(look("/elsewhere advisor", ctx.IDLE + 1), (None, True, True))

    def test_zoom_shows_a_nodes_children_and_a_leafs_transcript(self):
        with project(record(i, f"message {i} " + "x" * 8_000) for i in range(12)) as source:
            p = sync(source)
            p.append_nodes({(0, i): f"leaf {i}" for i in range(4)} | {(1, 0): "left", (1, 1): "right"})

            def zoom(ref, full=False):
                out = io.StringIO()
                with patch("sys.stdout", out):
                    ctx.cmd_zoom(ctx.Project("demo"), SimpleNamespace(ref=ref, full=full))
                return out.getvalue()

            self.assertRegex(zoom("0+4"), r"(?s)\[0\+2\].*left.*\[2\+2\].*right")
            self.assertIn("message 9", zoom("3"))
            self.assertNotIn("x" * 8_000, zoom("3"))
            self.assertEqual(zoom("3", full=True).count("x" * 8_000), 3)
