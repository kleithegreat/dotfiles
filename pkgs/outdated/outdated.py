#!/usr/bin/env python3
"""Check every version this NixOS flake pins or installs against upstream."""

import argparse
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, field
import datetime as dt
import email.utils
import json
import pathlib
import re
import subprocess
import sys
import time
import tomllib
import urllib.error
import urllib.parse
import urllib.request

GRACE_DAYS = 14
MAX_GITHUB_PAGES = 20
USER_AGENT = "flake-outdated/1.0"
PRERELEASE = re.compile(
    r"(?:^|[^a-z])(rc|alpha|beta|pre|dev|nightly|canary|insider|preview|snapshot)|\d+[ab]\d+",
    re.I,
)
ISO_DATE = re.compile(r"^\d{4}-\d{2}-\d{2}$")
DOTTED = re.compile(r"^\d+(?:\.\d+)*$")
COMMIT_SHA = re.compile(r"^[0-9a-f]{40}$")
SRI_HASH = re.compile(rb"sha(?:256|512)-[A-Za-z0-9+/]{43,}={0,2}")
PKGS_REF = re.compile(r"\bpkgs\.([A-Za-z_][A-Za-z0-9_-]*(?:\.[A-Za-z_][A-Za-z0-9_-]*)?)")
URL_TAG_PATTERNS = (
    r"/releases/(?:tag|download)/([^/?#]+)",
    r"/archive/(?:refs/tags/)?([^/?#]+)",
    r"/refs/tags/([^/?#]+)",
    r"/blob/([^/?#]+)",
)

REF_NODE = (
    "{ name target {"
    " ... on Commit { committedDate }"
    " ... on Tag { tagger { date } target { ... on Commit { committedDate } } }"
    " } }"
)
REL_NODE = "{ tagName publishedAt createdAt isPrerelease isDraft }"

PACKAGES_NIX = r"""
configs:
let
  try = x: let r = builtins.tryEval x; in if r.success then r.value else null;
  str = x: if x == null || builtins.isList x then null else toString x;
  step = cur: seg: if builtins.isAttrs cur && cur ? ${seg} then cur.${seg} else null;
  getPath = root: path: try (builtins.foldl' step root path);
  info = p:
    let
      src = try (p.src or null);
    in
    {
      name = try (p.name or null);
      pname = try (p.pname or null);
      version = try (p.version or null);
      position = try (p.meta.position or null);
      urls = map (x: str (try x)) [
        (src.gitRepoUrl or null)
        (src.url or null)
        (p.meta.changelog or null)
        (p.meta.homepage or null)
      ];
      srcUrl = str (try (src.url or null));
      hasHash = (try (src.outputHash or null)) != null;
      rev = str (try (src.rev or null));
      tag = str (try (src.tag or null));
    };
  ofHost = host:
    let
      c = host.config;
      hm = c.home-manager.users.kevin;
      namedAttrs = map (path: {
        attr = builtins.concatStringsSep "." path;
        drv = getPath host.pkgs path;
      }) ATTR_PATHS;
      collected =
        builtins.attrValues (host.pkgs.hypr or { })
        ++ hm.home.packages
        ++ c.environment.systemPackages
        ++ c.fonts.packages
        ++ c.boot.extraModulePackages
        ++ map (p: p.plugin or p) hm.programs.neovim.plugins
        ++ hm.programs.neovim.extraPackages;
    in
    namedAttrs ++ map (drv: { attr = null; inherit drv; }) collected;
in
  builtins.concatMap ofHost (builtins.attrValues configs)
  |> builtins.filter (x: builtins.isAttrs x.drv && x.drv ? drvPath)
  |> map (x: info x.drv // { inherit (x) attr; })
"""

MASTER_VERSIONS_NIX = r"""
pkgs:
let
  step = cur: seg: if builtins.isAttrs cur && cur ? ${seg} then cur.${seg} else null;
  get = path:
    let
      val = builtins.foldl' step pkgs path;
      res = builtins.tryEval (if builtins.isAttrs val && val ? version then val.version else null);
    in
    if res.success && builtins.isString res.value then res.value else null;
  first = paths:
    let
      hits = builtins.filter (x: x != null) (map get paths);
    in
    if hits == [ ] then null else builtins.head hits;
in
{
  ENTRIES
}
"""


@dataclass(frozen=True)
class Package:
    pname: str
    version: str
    attr: str
    owned: bool
    pkg_dir: str
    repo: tuple[str, str] | None
    urls: tuple[str, ...]
    src_url: str | None
    has_hash: bool
    rev: str | None
    tag: str | None


@dataclass(frozen=True)
class Finding:
    name: str
    have: str
    new: str
    attr: str = ""
    days: int | None = None
    note: str = ""
    kind: str = "pkg"


@dataclass(frozen=True)
class Unchecked:
    name: str
    have: str
    reason: str
    kind: str = "pkg"


@dataclass
class RepoScan:
    named: set[str]
    dotted: dict[str, str]
    pkg_dirs: dict[str, str]
    hashed_files: list[str]
    pkgs_paths: list[list[str]]


@dataclass
class Report:
    checked_count: int = 0
    current_count: int = 0
    base_skipped: int = 0
    unversioned_count: int = 0
    repo_behind: list[Finding] = field(default_factory=list)
    repo_unchecked: list[Unchecked] = field(default_factory=list)
    held_back: list[Finding] = field(default_factory=list)
    recent: list[Finding] = field(default_factory=list)
    nix_unchecked: list[Unchecked] = field(default_factory=list)
    no_upstream: list[str] = field(default_factory=list)

    @property
    def exit_code(self) -> int:
        # nixpkgs master moves every few minutes, so an input locked today passes.
        stale = [r for r in self.repo_behind if not (r.kind == "input" and r.days == 0)]
        return 1 if (stale or self.repo_unchecked) else 0


def version_key(version: str) -> tuple[int, ...]:
    nums = [int(n) for n in re.findall(r"\d+", version.split("+", 1)[0])]
    while len(nums) > 1 and nums[-1] == 0:
        nums.pop()
    return tuple(nums) if nums else (0,)


def version_scheme(version: str) -> str:
    base = version.split("+", 1)[0]
    if ISO_DATE.match(base):
        return "date"
    if DOTTED.match(base):
        return "dotted"
    return re.sub(r"\d+", "#", base)


def is_prerelease(version: str) -> bool:
    return bool(PRERELEASE.search(version.split("+", 1)[0]))


def base_versions(version: str) -> list[str]:
    base = version.split("+", 1)[0]
    candidates = [version, base]
    if not ISO_DATE.match(base):
        candidates.append(re.sub(r"-\d+$", "", base))
    return list(dict.fromkeys(c for c in candidates if c))


def github_repo(urls: list[str | None] | tuple[str, ...]) -> tuple[str, str] | None:
    for url in filter(None, urls):
        match = re.match(r"https://github\.com/([^/]+)/([^/#?]+)", url)
        if match:
            return match[1], match[2].removesuffix(".git")
    return None


def tag_hints(pkg: Package) -> list[str]:
    hints = [
        raw.removeprefix("refs/tags/")
        for raw in (pkg.tag, pkg.rev)
        if raw and not COMMIT_SHA.match(raw) and not raw.startswith("refs/heads/")
    ]
    for url in pkg.urls:
        for pat in URL_TAG_PATTERNS:
            match = re.search(pat, url)
            if match:
                unquoted = urllib.parse.unquote(match[1])
                hints.append(re.sub(r"\.(?:tar\.(?:gz|xz|bz2|zst)|tgz|zip)$", "", unquoted))
    return hints


def match_own_tag(
    version: str,
    tags: list[str],
    hints: list[str] | tuple[str, ...] = (),
) -> tuple[str, str, str] | None:
    candidates = base_versions(version)

    def pick(pool: list[str] | tuple[str, ...]) -> tuple[str, str, str] | None:
        for bv in candidates:
            hits = [
                t
                for t in pool
                if t.endswith(bv) and (len(t) == len(bv) or not t[-len(bv) - 1].isdigit())
            ]
            if hits:
                best = min(hits, key=lambda t: (len(t) - len(bv), t))
                return best, best.removesuffix(bv), bv
        return None

    matched_hints = [h for h in hints if h in tags] if tags else hints
    return pick(matched_hints) or pick(tags)


def select_stream(
    own: str,
    family: str,
    installed_date: str | None,
    releases: list[dict],
    refs: list[tuple[str, str]],
) -> tuple[list[tuple[str, str]], bool]:
    non_draft = [r for r in releases if not r["isDraft"]]
    stable = [(r["tagName"], r["date"]) for r in non_draft if not r["isPrerelease"] and r["date"]]
    uses_releases = any(r["tagName"] == own for r in non_draft) or any(
        tag.startswith(family) and (not installed_date or date >= installed_date)
        for tag, date in stable
    )
    if uses_releases:
        return stable, True
    dropped = {r["tagName"] for r in releases if r["isPrerelease"] or r["isDraft"]}
    return [(tag, date) for tag, date in refs if tag not in dropped and date], False


def newer_tags(
    matched_ver: str,
    family: str,
    candidates: list[tuple[str, str]],
) -> list[tuple[str, str]]:
    want_scheme = version_scheme(matched_ver)
    mine = version_key(matched_ver)
    by_ver: dict[tuple[int, ...], tuple[str, str]] = {}
    for tag, date in candidates:
        if not tag.startswith(family):
            continue
        rest = tag[len(family) :]
        if not rest[:1].isdigit() or is_prerelease(rest) or version_scheme(rest) != want_scheme:
            continue
        key = version_key(rest)
        if key > mine and (key not in by_ver or date < by_ver[key][0]):
            by_ver[key] = (date, rest)
    return sorted(by_ver.values(), key=lambda item: (item[0], version_key(item[1])))


def repology_check(rows: list[dict], srcname: str, installed: str) -> tuple[str, str | None]:
    matched = [
        r
        for r in rows
        if r.get("repo") == "nix_unstable"
        and r.get("srcname") == srcname
        and version_key(r["version"])[:2] >= version_key(installed)[:2]
    ]
    if not matched:
        return "unmatched", None
    if any(
        r.get("status") == "newest" and version_key(r["version"]) <= version_key(installed)
        for r in matched
    ):
        return "current", None
    if all(r.get("status") == "legacy" for r in matched):
        major = version_key(installed)[0]
        scheme = version_scheme(installed)
        track = [
            r["version"]
            for r in rows
            if r.get("status") in ("newest", "outdated", "legacy")
            and (r.get("srcname") or r.get("visiblename")) == srcname
            and not is_prerelease(r["version"])
            and version_scheme(r["version"]) == scheme
            and version_key(r["version"])[0] == major
        ]
        if not track:
            return "unknown", "no upstream releases"
        best = max(track, key=version_key)
        if version_key(best) > version_key(installed):
            return "behind", best
        return "current", None
    newest = [
        r["version"]
        for r in rows
        if r.get("status") == "newest" and not is_prerelease(r["version"])
    ]
    if not newest:
        return "unknown", "no upstream releases"
    if any(version_key(v) <= version_key(installed) for v in newest):
        return "current", None
    return "behind", max(newest, key=version_key)


def crate_index_url(name: str) -> str:
    low = name.lower()
    if len(low) <= 2:
        return f"https://index.crates.io/{len(low)}/{low}"
    if len(low) == 3:
        return f"https://index.crates.io/3/{low[0]}/{low}"
    return f"https://index.crates.io/{low[:2]}/{low[2:4]}/{low}"


def run_json(cmd: list[str]):
    out = subprocess.run(cmd, check=True, stdout=subprocess.PIPE, text=True).stdout
    return json.loads(out)


def gh_graphql(query: str) -> tuple[dict, dict[str, str]]:
    # gh exits 1 on partial GraphQL errors even when stdout carries valid data for the rest.
    res = subprocess.run(
        ["gh", "api", "graphql", "--raw-field", f"query={query}"],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    try:
        reply = json.loads(res.stdout) if res.stdout.strip() else {}
    except json.JSONDecodeError as exc:
        detail = res.stderr.strip() or res.stdout[:200]
        raise RuntimeError(f"GitHub GraphQL returned invalid JSON (exit {res.returncode}): {detail}") from exc
    data = reply.get("data")
    if not isinstance(data, dict) or not data:
        detail = reply.get("errors") or res.stderr.strip() or res.stdout[:200]
        raise RuntimeError(f"GitHub GraphQL failed (exit {res.returncode}): {detail}")
    errors = {
        err["path"][0]: err.get("message", "GraphQL error")
        for err in reply.get("errors", [])
        if err.get("path")
    }
    return data, errors


def norm_releases(nodes: list[dict]) -> list[dict]:
    return [
        {**node, "date": (node.get("publishedAt") or node.get("createdAt") or "")[:10]}
        for node in nodes
    ]


def norm_refs(nodes: list[dict]) -> list[tuple[str, str]]:
    out = []
    for node in nodes:
        target = node.get("target") or {}
        date = (
            target.get("committedDate")
            or (target.get("tagger") or {}).get("date")
            or (target.get("target") or {}).get("committedDate")
            or ""
        )[:10]
        out.append((node["name"], date))
    return out


def gh_conn(kind: str, count: int, after: str | None = None, query: str | None = None) -> str:
    extra = ""
    if after:
        extra += f", after: {json.dumps(after)}"
    if query:
        extra += f", query: {json.dumps(query)}"
    if kind == "releases":
        return (
            f"releases(first: {count}{extra}, orderBy: {{field: CREATED_AT, direction: DESC}})"
            f" {{ pageInfo {{ hasNextPage endCursor }} nodes {REL_NODE} }}"
        )
    return (
        f'refs(refPrefix: "refs/tags/", first: {count}{extra},'
        f" orderBy: {{field: TAG_COMMIT_DATE, direction: DESC}})"
        f" {{ pageInfo {{ hasNextPage endCursor }} nodes {REF_NODE} }}"
    )


def fetch_github(
    repo_queries: dict[tuple[str, str], list[str]],
) -> tuple[dict[tuple[str, str], dict], dict[tuple[str, str], str]]:
    repos = sorted(repo_queries)
    out: dict[tuple[str, str], dict] = {}
    errs: dict[tuple[str, str], str] = {}
    for start in range(0, len(repos), 15):
        batch = repos[start : start + 15]
        parts = []
        for idx, (owner, name) in enumerate(batch):
            lookups = "".join(
                f" m{j}: {gh_conn('refs', 50, query=vq)}"
                for j, vq in enumerate(repo_queries[(owner, name)])
            )
            parts.append(
                f"r{idx}: repository(owner: {json.dumps(owner)}, name: {json.dumps(name)}) {{"
                f" {gh_conn('releases', 50)} {gh_conn('refs', 50)}"
                " defaultBranchRef { target { oid ... on Commit { committedDate } } }"
                f"{lookups} }}"
            )
        data, qerrs = gh_graphql("{" + "".join(parts) + "}")
        for idx, repo in enumerate(batch):
            raw = data.get(f"r{idx}")
            if not raw:
                errs[repo] = qerrs.get(f"r{idx}", "repository not found")
                continue
            head = (raw.get("defaultBranchRef") or {}).get("target") or {}
            out[repo] = {
                "releases": norm_releases(raw["releases"]["nodes"]),
                "rel_page": raw["releases"]["pageInfo"],
                "refs": norm_refs(raw["refs"]["nodes"]),
                "ref_page": raw["refs"]["pageInfo"],
                "head": head.get("oid"),
                "head_date": (head.get("committedDate") or "")[:10],
                "matched": {
                    vq: norm_refs(raw[f"m{j}"]["nodes"])
                    for j, vq in enumerate(repo_queries[repo])
                },
            }
    return out, errs


def page_github(
    repo: tuple[str, str],
    info: dict,
    kind: str,
    own: str,
    need_date: str | None,
) -> bool:
    page_key = "rel_page" if kind == "releases" else "ref_page"

    def reached() -> bool:
        items = info[kind]
        page = info[page_key]
        if not page.get("hasNextPage") or not items or not need_date:
            return True
        seen = {x["tagName"] for x in items} if kind == "releases" else {t for t, _ in items}
        oldest = items[-1]["date"] if kind == "releases" else items[-1][1]
        return own in seen or bool(oldest and oldest < need_date)

    for _ in range(MAX_GITHUB_PAGES):
        if reached():
            return True
        cursor = info[page_key]["endCursor"]
        query = (
            f"{{ r: repository(owner: {json.dumps(repo[0])}, name: {json.dumps(repo[1])}) {{"
            f" {gh_conn(kind, 100, after=cursor)} }} }}"
        )
        data, _ = gh_graphql(query)
        conn = data["r"][kind]
        info[page_key] = conn["pageInfo"]
        nodes = conn["nodes"]
        info[kind].extend(norm_releases(nodes) if kind == "releases" else norm_refs(nodes))
    return reached()


def lock_age(locked: dict) -> int:
    return int(time.time() - locked["lastModified"]) // 86400


def check_inputs(locks: dict) -> tuple[list[Finding], list[Unchecked]]:
    nodes = locks["nodes"]
    direct = sorted(
        (name, nodes[target])
        for name, target in nodes[locks["root"]]["inputs"].items()
        if isinstance(target, str)
    )
    behind: list[Finding] = []
    unchecked: list[Unchecked] = []
    gh_inputs: list[tuple[str, dict, dict]] = []

    for name, node in direct:
        locked, orig = node["locked"], node["original"]
        if orig["type"] == "git":
            ref = orig.get("ref", "HEAD")
            res = subprocess.run(
                ["git", "ls-remote", orig["url"], ref],
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
            )
            sha = res.stdout.split()[0] if res.returncode == 0 and res.stdout.split() else ""
            if not sha:
                reason = res.stderr.strip() or "git ls-remote failed"
                unchecked.append(Unchecked(name, locked["rev"][:10], reason, kind="input"))
            elif sha != locked["rev"]:
                behind.append(
                    Finding(
                        name, locked["rev"][:10], sha[:10],
                        days=lock_age(locked), note=f"tracks {ref}", kind="input",
                    )
                )
        elif orig["type"] == "github":
            gh_inputs.append((name, locked, orig))
        else:
            rev = locked.get("rev", "?")[:10]
            unchecked.append(Unchecked(name, rev, f"unsupported input type {orig['type']}", kind="input"))

    if not gh_inputs:
        return behind, unchecked

    parts = []
    for idx, (_, _, orig) in enumerate(gh_inputs):
        ref = orig.get("ref")
        if ref:
            body = (
                f' branch: ref(qualifiedName: {json.dumps("refs/heads/" + ref)}) {{ target {{ oid }} }}'
                f' tag: ref(qualifiedName: {json.dumps("refs/tags/" + ref)}) {{ name }}'
                f" {gh_conn('releases', 30)} {gh_conn('refs', 30)}"
            )
        else:
            body = " defaultBranchRef { target { oid } }"
        parts.append(
            f"i{idx}: repository(owner: {json.dumps(orig['owner'])}, name: {json.dumps(orig['repo'])})"
            f" {{{body} }}"
        )

    data, qerrs = gh_graphql("{" + "".join(parts) + "}")
    for idx, (name, locked, orig) in enumerate(gh_inputs):
        raw = data.get(f"i{idx}")
        ref = orig.get("ref")
        if not raw:
            reason = qerrs.get(f"i{idx}", "repository not found")
            unchecked.append(Unchecked(name, locked["rev"][:10], reason, kind="input"))
            continue
        if not ref or raw.get("branch"):
            target = (raw.get("branch" if ref else "defaultBranchRef") or {}).get("target") or {}
            head = target.get("oid")
            if not head:
                unchecked.append(
                    Unchecked(name, locked["rev"][:10], f"no target for {ref or 'HEAD'}", kind="input")
                )
            elif head != locked["rev"]:
                behind.append(
                    Finding(
                        name, locked["rev"][:10], head[:10],
                        days=lock_age(locked), note=f"tracks {ref or 'HEAD'}", kind="input",
                    )
                )
        elif raw.get("tag"):
            match = re.match(r"^(.*?)(\d.*)$", ref)
            family, ver = (match[1], match[2]) if match else ("", ref)
            stream, _ = select_stream(
                ref,
                family,
                None,
                norm_releases(raw["releases"]["nodes"]),
                norm_refs(raw["refs"]["nodes"]),
            )
            newer = newer_tags(ver, family, stream)
            if newer:
                best = max(newer, key=lambda item: version_key(item[1]))[1]
                note = "tag in flake.nix; `nix flake update` never moves it"
                behind.append(Finding(name, ref, f"{family}{best}", note=note, kind="input"))
        else:
            unchecked.append(Unchecked(name, ref, f"ref {ref} not found", kind="input"))
    return behind, unchecked


def check_crates(store_root: pathlib.Path) -> tuple[list[Finding], list[Unchecked]]:
    toml_path = store_root / "desktopctl/Cargo.toml"
    lock_path = store_root / "desktopctl/Cargo.lock"
    if not toml_path.exists():
        return [], []

    manifest = tomllib.loads(toml_path.read_text())
    locked: dict[str, list[str]] = {}
    for crate in tomllib.loads(lock_path.read_text())["package"]:
        locked.setdefault(crate["name"], []).append(crate["version"])

    direct = sorted(
        {
            spec.get("package", name) if isinstance(spec, dict) else name
            for section in ("dependencies", "dev-dependencies", "build-dependencies")
            for name, spec in manifest.get(section, {}).items()
            if not (isinstance(spec, dict) and "path" in spec)
        }
    )

    def fetch_newest(pkg: str) -> str | None:
        req = urllib.request.Request(crate_index_url(pkg), headers={"User-Agent": USER_AGENT})
        with urllib.request.urlopen(req, timeout=30) as resp:
            lines = resp.read().decode().splitlines()
        published = [
            entry["vers"]
            for entry in map(json.loads, lines)
            if not entry["yanked"] and "-" not in entry["vers"].split("+", 1)[0]
        ]
        return max(published, key=version_key) if published else None

    behind: list[Finding] = []
    unchecked: list[Unchecked] = []
    with ThreadPoolExecutor(max_workers=8) as pool:
        futures = [(pkg, pool.submit(fetch_newest, pkg)) for pkg in direct]
        for pkg, fut in futures:
            have = locked.get(pkg)
            try:
                newest = fut.result()
            except Exception as exc:
                ver = max(have or ["?"], key=version_key)
                unchecked.append(Unchecked(pkg, ver, str(exc), kind="crate"))
                continue
            if not have or not newest:
                ver = have[0] if have else "?"
                unchecked.append(Unchecked(pkg, ver, "missing from Cargo.lock or crates.io", kind="crate"))
            elif newest not in have:
                behind.append(Finding(pkg, max(have, key=version_key), newest, kind="crate"))
    return behind, unchecked


def scan_repo(store_root: pathlib.Path) -> RepoScan:
    named: set[str] = set()
    dotted: dict[str, str] = {}
    pkgs_paths_set: set[tuple[str, ...]] = set()

    for top in ("home", "system", "hosts", "overlays"):
        base = store_root / top
        if not base.exists():
            continue
        for nix_file in base.rglob("*.nix"):
            text = nix_file.read_text(errors="ignore")
            for tok in re.findall(r"[A-Za-z0-9_][A-Za-z0-9_.-]*", text):
                named.add(tok)
                if "." in tok:
                    dash = tok.replace(".", "-")
                    named.add(dash)
                    named.update(part for part in tok.split(".") if part)
                    dotted[dash] = tok
                    dotted.setdefault(tok.rsplit(".", 1)[-1], tok)
            if top != "overlays":
                for match in PKGS_REF.finditer(text):
                    parts = tuple(match[1].split("."))
                    pkgs_paths_set.add(parts[:1])
                    if len(parts) > 1:
                        pkgs_paths_set.add(parts)

    pkgs_root = store_root / "pkgs"
    pkg_dirs = (
        {f.parent.name: str(f.parent.relative_to(store_root)) for f in pkgs_root.rglob("default.nix")}
        if pkgs_root.exists()
        else {}
    )
    hashed_files = [
        str(f.relative_to(store_root))
        for f in store_root.rglob("*.nix")
        if f.is_file() and SRI_HASH.search(f.read_bytes())
    ]
    return RepoScan(
        named=named,
        dotted=dotted,
        pkg_dirs=pkg_dirs,
        hashed_files=hashed_files,
        pkgs_paths=[list(p) for p in sorted(pkgs_paths_set)],
    )


def evaluate_packages(flake: str, pkgs_paths: list[list[str]]) -> tuple[list[dict], int]:
    overlay_names = run_json(
        [
            "nix",
            "eval",
            "--json",
            f"{flake}#overlays.default",
            "--apply",
            "o: builtins.attrNames (o { } { })",
        ]
    )
    all_paths: list[list[str]] = []
    seen_paths: set[tuple[str, ...]] = set()
    for path in [[name] for name in overlay_names] + pkgs_paths:
        key = tuple(path)
        if key not in seen_paths:
            seen_paths.add(key)
            all_paths.append(path)

    nix_paths = (
        "[ "
        + " ".join("[ " + " ".join(json.dumps(seg) for seg in path) + " ]" for path in all_paths)
        + " ]"
    )
    raw = run_json(
        [
            "nix",
            "eval",
            "--json",
            f"{flake}#nixosConfigurations",
            "--apply",
            PACKAGES_NIX.replace("ATTR_PATHS", nix_paths),
        ]
    )

    unique: dict[tuple[str, str], dict] = {}
    unversioned: set[str] = set()
    for entry in raw:
        if entry["pname"] and entry["version"]:
            key = (entry["pname"], entry["version"])
            if key not in unique or (entry["attr"] and not unique[key]["attr"]):
                unique[key] = entry
        else:
            unversioned.add(entry.get("name") or entry.get("attr") or "<unnamed>")
    return sorted(unique.values(), key=lambda p: p["pname"].lower()), len(unversioned)


def classify_packages(
    raw_packages: list[dict],
    store_root: pathlib.Path,
    scan: RepoScan,
) -> tuple[list[Package], list[str], int, set[str]]:
    store_prefix = f"{store_root}/"
    hashed_dirs = {str(pathlib.PurePath(f).parent) for f in scan.hashed_files}
    active: list[Package] = []
    no_upstream: list[str] = []
    base_skipped = 0
    seen_dirs: set[str] = set()

    for entry in raw_packages:
        pos = re.sub(r":\d+$", "", entry["position"] or "")
        attr_leaf = (entry["attr"] or "").rsplit(".", 1)[-1]
        if pos.startswith(store_prefix):
            pkg_dir = str(pathlib.PurePath(pos.removeprefix(store_prefix)).parent)
        else:
            pkg_dir = scan.pkg_dirs.get(attr_leaf) or scan.pkg_dirs.get(entry["pname"]) or ""
        owned = bool(pkg_dir)
        by_name = re.search(r"pkgs/by-name/../([^/]+)/package\.nix$", pos)
        attr = by_name[1] if by_name else (attr_leaf or entry["pname"])

        if not owned and not {attr, entry["pname"], entry["pname"].replace(".", "-")} & scan.named:
            base_skipped += 1
            continue

        urls = tuple(u for u in entry["urls"] if u)
        repo = github_repo(urls)
        src_url = entry["srcUrl"]
        has_remote = bool(src_url and src_url.startswith(("http://", "https://")))

        if owned and not repo and not has_remote and not entry["hasHash"] and pkg_dir not in hashed_dirs:
            no_upstream.append(entry["pname"])
            continue
        if owned:
            seen_dirs.add(pkg_dir)

        active.append(
            Package(
                pname=entry["pname"],
                version=entry["version"],
                attr=attr,
                owned=owned,
                pkg_dir=pkg_dir,
                repo=repo,
                urls=urls,
                src_url=src_url,
                has_hash=bool(entry["hasHash"]),
                rev=entry["rev"],
                tag=entry["tag"],
            )
        )
    return active, sorted(no_upstream, key=str.lower), base_skipped, seen_dirs


def check_github_package(
    pkg: Package,
    info: dict,
    today: dt.date,
) -> tuple[str, Finding | str | None]:
    dated = re.search(r"unstable-(\d{4}-\d\d-\d\d)", pkg.version)
    if dated and info["head"] and info["head_date"]:
        if pkg.rev == info["head"]:
            return "current", None
        late = (dt.date.fromisoformat(info["head_date"]) - dt.date.fromisoformat(dated[1])).days
        new = f"{info['head'][:10]} ({info['head_date']})"
        return "behind", Finding(pkg.pname, pkg.version, new, attr=pkg.attr, days=late)

    query_key = base_versions(pkg.version)[-1]
    matched_tags = dict(info["matched"].get(query_key, []))
    all_tags = (
        list(matched_tags)
        + [r["tagName"] for r in info["releases"]]
        + [tag for tag, _ in info["refs"]]
    )
    hit = match_own_tag(pkg.version, all_tags, tag_hints(pkg))
    if not hit:
        return "unmatched", None

    own_tag, family, matched_ver = hit
    inst_date = matched_tags.get(own_tag) or next(
        (r["date"] for r in info["releases"] if r["tagName"] == own_tag),
        None,
    )
    assert pkg.repo is not None
    if not page_github(pkg.repo, info, "releases", own_tag, inst_date):
        return "truncated", f"GitHub pagination limit ({MAX_GITHUB_PAGES} pages) reached"

    stream, used_rels = select_stream(own_tag, family, inst_date, info["releases"], info["refs"])
    if not used_rels:
        if not page_github(pkg.repo, info, "refs", own_tag, inst_date):
            return "truncated", f"GitHub pagination limit ({MAX_GITHUB_PAGES} pages) reached"
        stream, _ = select_stream(own_tag, family, inst_date, info["releases"], info["refs"])

    newer = newer_tags(matched_ver, family, stream)
    if not newer:
        return "current", None

    late = (today - dt.date.fromisoformat(newer[0][0])).days
    newest = max(newer, key=lambda item: version_key(item[1]))[1]
    label = f"{len(newer)} release{'s' if len(newer) != 1 else ''}"
    return "behind", Finding(pkg.pname, pkg.version, newest, attr=pkg.attr, days=late, note=label)


def check_electron_feed(pkg: Package, feed: str) -> tuple[str, Finding | str | None]:
    """An electron-builder app publishes its newest version as `version:` in latest-linux.yml."""
    try:
        req = urllib.request.Request(feed, headers={"User-Agent": USER_AGENT})
        with urllib.request.urlopen(req, timeout=30) as resp:
            newest = re.search(r"^version: *['\"]?([^'\"\s]+)", resp.read().decode(), re.M)
    except Exception as exc:
        return "error", str(exc)
    if not newest:
        return "error", "no version in the update feed"
    if version_key(newest[1]) > version_key(pkg.version):
        return "behind", Finding(pkg.pname, pkg.version, newest[1], attr=pkg.attr)
    return "current", None


def check_last_modified(pkg: Package, today: dt.date) -> tuple[str, Finding | str | None]:
    assert pkg.src_url is not None
    try:
        req = urllib.request.Request(pkg.src_url, method="HEAD", headers={"User-Agent": USER_AGENT})
        with urllib.request.urlopen(req, timeout=30) as resp:
            header = resp.headers.get("Last-Modified")
        if not header:
            return "error", "no Last-Modified header"
        last_mod = email.utils.parsedate_to_datetime(header).astimezone(dt.timezone.utc).date()
    except Exception as exc:
        return "error", str(exc)

    last_mod_iso = last_mod.isoformat()
    if last_mod_iso > pkg.version:
        days = (today - last_mod).days
        finding = Finding(
            pkg.pname, pkg.version, last_mod_iso, attr=pkg.attr, days=days, note="Last-Modified"
        )
        return "behind", finding
    return "current", None


def repology_lookup(attr: str, version: str, last_req: list[float]) -> tuple[str, str | None]:
    """Raises URLError when Repology cannot be reached at all."""
    for name in (attr, f"kdePackages.{attr}"):
        wait = 1.1 - (time.monotonic() - last_req[0])
        if wait > 0:
            time.sleep(wait)
        last_req[0] = time.monotonic()
        qs = urllib.parse.urlencode(
            dict(repo="nix_unstable", name_type="srcname", target_page="api_v1_project", name=name)
        )
        req = urllib.request.Request(
            f"https://repology.org/tools/project-by?{qs}",
            headers={"User-Agent": USER_AGENT},
        )
        try:
            with urllib.request.urlopen(req, timeout=20) as resp:
                rows = json.load(resp)
        except urllib.error.HTTPError as exc:
            if exc.code == 404:
                continue
            return "error", f"Repology HTTP {exc.code}"
        except urllib.error.URLError:
            raise
        except Exception as exc:
            return "error", f"Repology error: {exc}"
        status, detail = repology_check(rows, name, version)
        if status != "unmatched":
            return status, detail
    return "unknown", "not in Repology"


def master_versions(
    flake: str,
    locks: dict,
    findings: list[Finding],
    dotted: dict[str, str],
) -> dict[str, str | None]:
    nodes = locks["nodes"]
    master_input = next(
        (
            name
            for name, target in nodes[locks["root"]]["inputs"].items()
            if isinstance(target, str)
            and nodes[target]["original"].get("owner") == "NixOS"
            and nodes[target]["original"].get("repo") == "nixpkgs"
            and nodes[target]["original"].get("ref") == "master"
        ),
        None,
    )
    if not master_input or not findings:
        return {}

    entries = []
    for item in findings:
        candidates = list(
            dict.fromkeys(
                filter(
                    None,
                    (
                        dotted.get(item.name),
                        dotted.get(item.attr),
                        item.attr,
                        item.name,
                        f"kdePackages.{item.attr}",
                        f"vimPlugins.{item.attr}",
                        f"vimPlugins.{item.name.replace('.', '-')}",
                    ),
                )
            )
        )
        nix_paths = " ".join(
            "[ " + " ".join(json.dumps(seg) for seg in cand.split(".")) + " ]" for cand in candidates
        )
        entries.append(f"  {json.dumps(f'{item.name}:{item.have}')} = first [ {nix_paths} ];")

    expr = MASTER_VERSIONS_NIX.replace("  ENTRIES", "\n".join(entries))
    return run_json(
        [
            "nix",
            "eval",
            "--inputs-from",
            flake,
            "--json",
            f"{master_input}#legacyPackages.x86_64-linux",
            "--apply",
            expr,
        ]
    )


def check_packages(active: list[Package], today: dt.date, report: Report) -> None:
    repo_queries: dict[tuple[str, str], set[str]] = {}
    for pkg in active:
        if pkg.repo:
            repo_queries.setdefault(pkg.repo, set()).add(base_versions(pkg.version)[-1])

    gh_data, gh_errs = fetch_github({repo: sorted(qs) for repo, qs in repo_queries.items()})
    last_repology = [0.0]
    repology_outage = None

    for pkg in active:
        if pkg.repo and pkg.repo in gh_data:
            status, payload = check_github_package(pkg, gh_data[pkg.repo], today)
            if status == "current":
                report.current_count += 1
                continue
            if status == "behind":
                assert isinstance(payload, Finding)
                if pkg.owned:
                    report.repo_behind.append(payload)
                elif payload.days is None or payload.days > GRACE_DAYS:
                    report.held_back.append(payload)
                else:
                    report.recent.append(payload)
                continue
            if status == "truncated":
                target = report.repo_unchecked if pkg.owned else report.nix_unchecked
                target.append(Unchecked(pkg.pname, pkg.version, str(payload)))
                continue

        feed = next((url for url in pkg.urls if url.endswith("/latest-linux.yml")), None)
        dated = ISO_DATE.match(pkg.version) and pkg.src_url and pkg.src_url.startswith(("http://", "https://"))
        if pkg.owned and not pkg.repo and (feed or dated):
            status, payload = check_electron_feed(pkg, feed) if feed else check_last_modified(pkg, today)
            if status == "current":
                report.current_count += 1
            elif status == "behind":
                assert isinstance(payload, Finding)
                report.repo_behind.append(payload)
            else:
                report.repo_unchecked.append(Unchecked(pkg.pname, pkg.version, str(payload)))
            continue

        if not pkg.owned:
            # A dead host costs a lookup its full timeout, so the first one speaks for the rest.
            if not repology_outage:
                try:
                    status, detail = repology_lookup(pkg.attr, pkg.version, last_repology)
                except urllib.error.URLError as exc:
                    repology_outage = f"Repology unreachable: {exc.reason}"
            if repology_outage:
                status, detail = "error", repology_outage
            if status == "current":
                report.current_count += 1
            elif status == "behind":
                assert detail is not None
                report.held_back.append(
                    Finding(pkg.pname, pkg.version, detail, attr=pkg.attr, note="Repology")
                )
            else:
                reason = detail or (gh_errs.get(pkg.repo) if pkg.repo else None) or "no upstream"
                report.nix_unchecked.append(Unchecked(pkg.pname, pkg.version, reason))
        else:
            reason = (
                gh_errs.get(pkg.repo)
                if pkg.repo and pkg.repo in gh_errs
                else (f"tag {pkg.version} not found on GitHub" if pkg.repo else "no upstream source")
            )
            report.repo_unchecked.append(Unchecked(pkg.pname, pkg.version, reason))


def format_nixpkgs_rows(findings: list[Finding], masters: dict[str, str | None]) -> list[str]:
    ordered = sorted(findings, key=lambda r: (r.days is None, -(r.days or 0), r.name.lower()))
    lines = []
    for item in ordered:
        parts = []
        if item.days is not None:
            parts.append(f"{item.days}d")
        if item.note:
            parts.append(item.note)
        master_ver = masters.get(f"{item.name}:{item.have}")
        if master_ver:
            parts.append(f"master {master_ver}")
        lines.append(
            f"  {item.name[:30]:32}{item.have[:24]:26}-> {item.new[:24]:26}{', '.join(parts)}"
        )
    return lines


def render_report(report: Report, masters: dict[str, str | None]) -> str:
    pkg_behind = sum(1 for r in report.repo_behind if r.kind == "pkg")
    pkg_unchecked = sum(1 for r in report.repo_unchecked if r.kind == "pkg")
    lines = [
        f"{report.checked_count} packages checked"
        f" ({report.base_skipped} base-system left out, {report.unversioned_count} unversioned):"
        f" {report.current_count} current,"
        f" {pkg_behind + len(report.held_back)} behind,"
        f" {len(report.recent)} recent,"
        f" {pkg_unchecked + len(report.nix_unchecked)} unchecked",
    ]
    if report.no_upstream:
        lines.append(f"No upstream recorded: {', '.join(report.no_upstream)}")

    lines.append("\nRepo pins")
    kind_order = {"input": 0, "crate": 1, "pkg": 2}
    pin_rows = [
        (
            kind_order[r.kind],
            0,
            -(r.days or 0) if r.kind == "pkg" else 0,
            r.name.lower(),
            f"  {r.kind:6} {r.name:24}{r.have:22}-> {r.new:22}"
            f"{f'{r.days}d ' if r.days is not None else ''}{r.note}".rstrip(),
        )
        for r in report.repo_behind
    ] + [
        (
            kind_order[u.kind],
            1,
            0,
            u.name.lower(),
            f"  {u.kind:6} {u.name:24}{u.have:22}UNCHECKED: {u.reason}",
        )
        for u in report.repo_unchecked
    ]
    if pin_rows:
        lines.extend(row[4] for row in sorted(pin_rows))
    else:
        lines.append("  (all clean)")

    lines.append(f"\nHeld back by nixpkgs (>{GRACE_DAYS}d or Repology)")
    lines.extend(format_nixpkgs_rows(report.held_back, masters))

    lines.append(f"\nRecently superseded in nixpkgs (<={GRACE_DAYS}d)")
    lines.extend(format_nixpkgs_rows(report.recent, masters))

    lines.append("\nUnchecked (nixpkgs)")
    for item in report.nix_unchecked:
        lines.append(f"  {item.name[:30]:32}{item.have[:24]:26}{item.reason}")
    return "\n".join(lines)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("flake", nargs="?", help="Flake ref (default: git root of cwd)")
    flake = (
        parser.parse_args().flake
        or subprocess.run(
            ["git", "rev-parse", "--show-toplevel"],
            check=True,
            stdout=subprocess.PIPE,
            text=True,
        ).stdout.strip()
    )

    store_root = pathlib.Path(run_json(["nix", "flake", "prefetch", "--json", flake])["storePath"])
    locks = json.loads((store_root / "flake.lock").read_text())
    scan = scan_repo(store_root)
    raw_packages, unversioned_count = evaluate_packages(flake, scan.pkgs_paths)
    active, no_upstream, base_skipped, seen_dirs = classify_packages(raw_packages, store_root, scan)

    report = Report(
        checked_count=len(active),
        base_skipped=base_skipped,
        unversioned_count=unversioned_count,
        no_upstream=no_upstream,
    )
    check_packages(active, dt.date.today(), report)

    for rel in scan.hashed_files:
        if str(pathlib.PurePath(rel).parent) not in seen_dirs:
            report.repo_unchecked.append(
                Unchecked(pathlib.PurePath(rel).parent.name, "unaccounted hash", rel)
            )

    inputs_behind, inputs_unchecked = check_inputs(locks)
    crates_behind, crates_unchecked = check_crates(store_root)
    report.repo_behind.extend(inputs_behind)
    report.repo_behind.extend(crates_behind)
    report.repo_unchecked.extend(inputs_unchecked)
    report.repo_unchecked.extend(crates_unchecked)

    masters = master_versions(flake, locks, report.held_back + report.recent, scan.dotted)
    print(render_report(report, masters))
    sys.exit(report.exit_code)


if __name__ == "__main__":
    main()
