import datetime as dt
import json
import pathlib
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import outdated


def make_pkg(**overrides):
    defaults = dict(
        pname="demo",
        version="1.0.0",
        attr="demo",
        owned=False,
        pkg_dir="",
        repo=("owner", "demo"),
        urls=("https://github.com/owner/demo",),
        src_url=None,
        has_hash=False,
        rev=None,
        tag=None,
    )
    return outdated.Package(**(defaults | overrides))


class OutdatedTest(unittest.TestCase):
    def test_version_key_and_trailing_zeros(self):
        self.assertLess(outdated.version_key("0.9"), outdated.version_key("0.10"))
        self.assertLess(outdated.version_key("49"), outdated.version_key("50.1"))
        self.assertLess(outdated.version_key("26.09.4"), outdated.version_key("26.11"))
        self.assertEqual(outdated.version_key("02.09.02.65"), outdated.version_key("2.9.2.65"))
        self.assertEqual(outdated.version_key("26.11"), outdated.version_key("26.11.0"))
        self.assertEqual(outdated.version_key("162.0"), outdated.version_key("162.0.0"))
        self.assertEqual(outdated.version_key("6.0"), outdated.version_key("6.00"))
        self.assertEqual(outdated.version_key("7.993"), outdated.version_key("7.993.0"))
        self.assertEqual(outdated.version_key("3.5.0+2.304"), outdated.version_key("3.5.0"))
        self.assertEqual(outdated.version_key("10.6p2"), outdated.version_key("10.6_p2"))

    def test_prerelease_detection(self):
        for pre in (
            "1.0.0-rc1",
            "1.0.0-alpha.1",
            "2.0-beta2",
            "27.05-pre",
            "0.1.18-nightly.20261224.6746",
            "0.1.8-preview.20261109.4440",
            "1.2.3-canary.0",
            "3.16.0a1",
            "1.0b2",
        ):
            self.assertTrue(outdated.is_prerelease(pre), pre)
        for stable in ("0.1.17", "2.051", "2017a", "10.6p2", "1.238-1", "2026-09-10"):
            self.assertFalse(outdated.is_prerelease(stable), stable)

    def test_tag_families_and_base_versions(self):
        self.assertEqual(outdated.base_versions("3.5.0+2.304"), ["3.5.0+2.304", "3.5.0"])
        self.assertEqual(outdated.base_versions("0.100-1"), ["0.100-1", "0.100"])
        self.assertEqual(outdated.base_versions("2026-09-10"), ["2026-09-10"])

        self.assertEqual(
            outdated.match_own_tag("0.3.47", ["@magnitudedev/cli@0.3.47", "@magnitudedev/cli@0.3.52"]),
            ("@magnitudedev/cli@0.3.47", "@magnitudedev/cli@", "0.3.47"),
        )
        self.assertEqual(
            outdated.match_own_tag("1.30.0", ["v.1.30.0", "v.2.0.0"]),
            ("v.1.30.0", "v.", "1.30.0"),
        )
        self.assertEqual(
            outdated.match_own_tag("0.5.0", ["rust-v0.5.0", "desktop-v0.9.0", "v1.0.0"]),
            ("rust-v0.5.0", "rust-v", "0.5.0"),
        )
        self.assertEqual(
            outdated.match_own_tag(
                "0.100-1",
                ["nerd-v3.2-compat", "v0.100", "nvim-web-devicons-v0.100.0"],
                ["v0.100"],
            ),
            ("v0.100", "v", "0.100"),
        )
        self.assertEqual(
            outdated.match_own_tag("3.5.0+2.304", ["v3.5.1", "v3.5.0"]),
            ("v3.5.0", "v", "3.5.0"),
        )
        self.assertIsNone(outdated.match_own_tag("0.1.8", ["v10.1.8"]))

        pkg = make_pkg(
            urls=(
                "https://github.com/bambulab/BambuStudio/releases/download/v02.09.02.65/app.AppImage",
                "https://github.com/bambulab/BambuStudio/releases/tag/v02.08.00.50",
            )
        )
        self.assertEqual(
            outdated.match_own_tag("02.09.02.65", ["v02.09.02.65", "v02.08.00.50"], outdated.tag_hints(pkg)),
            ("v02.09.02.65", "v", "02.09.02.65"),
        )

        codex_pkg = make_pkg(
            urls=("https://raw.githubusercontent.com/openai/codex/refs/tags/rust-v0.177.4/CHANGELOG.md",)
        )
        self.assertIn("rust-v0.177.4", outdated.tag_hints(codex_pkg))

    def test_scheme_filtering_rejects_false_alarms(self):
        noto = outdated.newer_tags(
            "2.051",
            "v",
            [
                ("v2026-09-24-unicode18_0", "2026-09-24"),
                ("v2018-04-24-pistol-update", "2018-04-24"),
                ("v2.051", "2025-09-15"),
            ],
        )
        self.assertEqual(noto, [])

        devicons = outdated.newer_tags(
            "0.100",
            "v",
            [
                ("nerd-v3.2-compat", "2024-01-01"),
                ("v3.2-compat", "2024-01-01"),
                ("v0.100", "2024-06-01"),
            ],
        )
        self.assertEqual(devicons, [])

        rebuild = outdated.newer_tags(
            "27.05",
            "",
            [
                ("2016-09-01", "2016-09-01"),
                ("27.05-pre", "2026-12-01"),
                ("26.11", "2026-11-30"),
            ],
        )
        self.assertEqual(rebuild, [])

        mono = outdated.newer_tags(
            "0.5.0",
            "rust-v",
            [
                ("desktop-v0.9.0", "2026-12-01"),
                ("v1.0.0", "2026-12-01"),
                ("rust-v0.5.1", "2026-11-20"),
                ("rust-v0.6.0-rc1", "2026-12-10"),
            ],
        )
        self.assertEqual(mono, [("2026-11-20", "0.5.1")])

        dated = outdated.newer_tags(
            "2026-09-10",
            "",
            [
                ("2026-11-01", "2026-11-01"),
                ("2026-11-01-hotfix", "2026-11-02"),
                ("2.0.0", "2026-12-01"),
            ],
        )
        self.assertEqual(dated, [("2026-11-01", "2026-11-01")])

    def test_select_stream_ignores_bare_tags_when_releases_exist(self):
        releases = [
            {"tagName": "v.1.30.0", "date": "2025-07-30", "isPrerelease": False, "isDraft": False},
            {"tagName": "v.1.29.0", "date": "2025-05-08", "isPrerelease": False, "isDraft": False},
        ]
        refs = [("v.2.0.0", "2026-03-01"), ("v.1.30.0", "2025-07-30")]
        stream, used_rels = outdated.select_stream("v.1.30.0", "v.", "2025-07-30", releases, refs)
        self.assertTrue(used_rels)
        self.assertEqual(outdated.newer_tags("1.30.0", "v.", stream), [])

        tag_only, used_rels = outdated.select_stream(
            "v0.57.0",
            "v",
            "2026-10-01",
            [],
            [("v0.58.0", "2026-12-01"), ("v0.57.0", "2026-10-01")],
        )
        self.assertFalse(used_rels)
        self.assertEqual(outdated.newer_tags("0.57.0", "v", tag_only), [("2026-12-01", "0.58.0")])

    def test_repology_wrong_project_and_legacy_track(self):
        ark_rows = [{"repo": "nix_unstable", "srcname": "ark", "version": "0.1.252", "status": "newest"}]
        self.assertEqual(outdated.repology_check(ark_rows, "ark", "26.12.0"), ("unmatched", None))

        wget_rows = [
            {"repo": "nix_unstable", "srcname": "wget", "version": "1.25.0", "status": "legacy"},
            {"repo": "nix_unstable", "srcname": "wget2", "version": "2.2.1", "status": "outdated"},
            {"repo": "debian_12", "srcname": "wget2", "version": "1.99.1", "status": "outdated"},
            {"repo": "alpine_edge", "srcname": "wget2", "version": "2.3.0", "status": "newest"},
            {"repo": "arch", "srcname": "wget", "version": "1.25.0", "status": "outdated"},
        ]
        self.assertEqual(outdated.repology_check(wget_rows, "wget", "1.25.0"), ("current", None))

        wget_old = [
            {"repo": "nix_unstable", "srcname": "wget", "version": "1.24.5", "status": "legacy"},
            {"repo": "debian_12", "srcname": "wget2", "version": "1.99.1", "status": "outdated"},
            {"repo": "alpine_edge", "srcname": "wget2", "version": "2.3.0", "status": "newest"},
            {"repo": "arch", "srcname": "wget", "version": "1.25.0", "status": "outdated"},
        ]
        self.assertEqual(outdated.repology_check(wget_old, "wget", "1.24.5"), ("behind", "1.25.0"))

        py_rows = [
            {"repo": "nix_unstable", "srcname": "python3", "version": "3.14.10", "status": "outdated"},
            {"repo": "arch", "srcname": "python", "version": "3.15.3", "status": "newest"},
        ]
        self.assertEqual(outdated.repology_check(py_rows, "python3", "3.14.10"), ("behind", "3.15.3"))

        steam_rows = [
            {"repo": "nix_unstable", "srcname": "steam", "version": "1.0.0.87", "status": "newest"},
            {"repo": "other", "srcname": "steam", "version": "6.1", "status": "newest"},
        ]
        self.assertEqual(outdated.repology_check(steam_rows, "steam", "1.0.0.87"), ("current", None))

        ahead_rows = [
            {"repo": "nix_unstable", "srcname": "vscode", "version": "1.151.0", "status": "outdated"},
            {"repo": "arch", "srcname": "vscode", "version": "1.151.1", "status": "newest"},
        ]
        self.assertEqual(outdated.repology_check(ahead_rows, "vscode", "1.150.0"), ("behind", "1.151.1"))
        ahead_rows[0].update(version="1.151.1", status="newest")
        self.assertEqual(outdated.repology_check(ahead_rows, "vscode", "1.150.0"), ("behind", "1.151.1"))

        discord_rows = [
            {"repo": "nix_unstable", "srcname": "discord", "version": "1.0.173", "status": "unique"}
        ]
        self.assertEqual(
            outdated.repology_check(discord_rows, "discord", "1.0.173"),
            ("unknown", "no upstream releases"),
        )

    def test_electron_update_feed_gives_the_newest_version(self):
        feed = "https://example.com/latest-linux.yml"
        for have, behind in (("1.9.0", ["1.14.0"]), ("1.14.0", [])):
            pkg = make_pkg(version=have, owned=True, repo=None, urls=(feed,))
            report = outdated.Report(checked_count=1)
            with (
                patch.object(outdated, "fetch_github", return_value=({}, {})),
                patch.object(outdated.urllib.request, "urlopen") as urlopen,
            ):
                urlopen.return_value.__enter__.return_value.read.return_value = b"version: 1.14.0\nfiles: []\n"
                outdated.check_packages([pkg], dt.date(2026, 12, 24), report)
            self.assertEqual([r.new for r in report.repo_behind], behind)
            self.assertEqual(report.repo_unchecked, [])

    def test_repology_going_down_mid_run_stops_the_lookups(self):
        pkgs = [make_pkg(pname=name, attr=name, version="1.0", repo=None) for name in ("eza", "jq", "tree")]
        report = outdated.Report(checked_count=3)
        down = outdated.urllib.error.URLError("timed out")
        with (
            patch.object(outdated, "fetch_github", return_value=({}, {})),
            patch.object(outdated, "repology_lookup", side_effect=[("current", None), down]) as lookup,
        ):
            outdated.check_packages(pkgs, dt.date(2026, 12, 24), report)

        self.assertEqual(lookup.call_count, 2)
        self.assertEqual(report.current_count, 1)
        self.assertEqual(
            [(u.name, u.reason) for u in report.nix_unchecked],
            [("jq", "Repology unreachable: timed out"), ("tree", "Repology unreachable: timed out")],
        )

    def test_recent_nixpkgs_not_counted_as_current_and_keeps_exit_zero(self):
        codex = make_pkg(pname="codex", attr="codex", version="0.177.4", repo=("openai", "codex"))
        gh_data = {
            ("openai", "codex"): {
                "releases": [
                    {
                        "tagName": "rust-v0.180.0",
                        "date": "2026-12-20",
                        "isPrerelease": False,
                        "isDraft": False,
                    },
                    {
                        "tagName": "rust-v0.177.4",
                        "date": "2026-12-12",
                        "isPrerelease": False,
                        "isDraft": False,
                    },
                ],
                "rel_page": {"hasNextPage": False, "endCursor": None},
                "refs": [],
                "ref_page": {"hasNextPage": False, "endCursor": None},
                "head": None,
                "head_date": "",
                "matched": {"0.177.4": [("rust-v0.177.4", "2026-12-12")]},
            }
        }
        report = outdated.Report(checked_count=1)
        with patch.object(outdated, "fetch_github", return_value=(gh_data, {})):
            outdated.check_packages([codex], dt.date(2026, 12, 24), report)

        self.assertEqual(report.current_count, 0)
        self.assertEqual(report.held_back, [])
        self.assertEqual(len(report.recent), 1)
        self.assertEqual(report.recent[0].name, "codex")
        self.assertEqual(report.recent[0].new, "0.180.0")
        self.assertEqual(report.recent[0].days, 4)
        self.assertEqual(report.exit_code, 0)

        rendered = outdated.render_report(report, {"codex:0.177.4": "0.180.0"})
        self.assertIn("0 current, 0 behind, 1 recent, 0 unchecked", rendered)
        self.assertIn("Recently superseded in nixpkgs (<=14d)", rendered)
        self.assertIn("codex", rendered)
        self.assertIn("master 0.180.0", rendered)

    def test_no_upstream_owned_packages_are_listed_and_do_not_fail(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            (root / "pkgs/tree-sitter-bend2").mkdir(parents=True)
            (root / "pkgs/tree-sitter-bend2/default.nix").write_text("{ }\n")
            (root / "pkgs/magnitude").mkdir(parents=True)
            (root / "pkgs/magnitude/default.nix").write_text(
                'hash = "sha256-SLuN+jFfzbH5HWtpH86PS/cj4HC24FWhxXDD0myZbvg=";\n'
            )
            scan = outdated.scan_repo(root)
            raw = [
                {
                    "name": "tree-sitter-bend-2.0.40",
                    "pname": "tree-sitter-bend",
                    "version": "2.0.40",
                    "attr": "tree-sitter-bend2",
                    "position": "/nix/store/nixpkgs/build-grammar.nix:1",
                    "urls": [None, None, None, None],
                    "srcUrl": None,
                    "hasHash": False,
                    "rev": None,
                    "tag": None,
                },
                {
                    "name": "magnitude-0.3.47",
                    "pname": "magnitude",
                    "version": "0.3.47",
                    "attr": "magnitude",
                    "position": f"{root}/pkgs/magnitude/default.nix:1",
                    "urls": [None, None, None, "https://magnitude.dev"],
                    "srcUrl": None,
                    "hasHash": False,
                    "rev": None,
                    "tag": None,
                },
            ]
            active, no_upstream, base_skipped, seen_dirs = outdated.classify_packages(raw, root, scan)

        self.assertEqual(no_upstream, ["tree-sitter-bend"])
        self.assertEqual([p.pname for p in active], ["magnitude"])
        self.assertEqual(base_skipped, 0)
        self.assertEqual(seen_dirs, {"pkgs/magnitude"})

        report = outdated.Report(no_upstream=no_upstream)
        self.assertEqual(report.exit_code, 0)
        self.assertIn("No upstream recorded: tree-sitter-bend", outdated.render_report(report, {}))

    def test_dotted_pname_is_not_cut_down_to_its_last_part(self):
        entry = dict(
            name="copilot.lua-3.2.10", pname="copilot.lua", version="3.2.10", attr=None, position=None,
            urls=["https://github.com/zbirenbaum/copilot.lua"], srcUrl=None, hasHash=True, rev=None, tag=None,
        )
        scan = outdated.RepoScan({"copilot-lua"}, {}, {}, [], [])
        active, *_ = outdated.classify_packages([entry], pathlib.Path("/repo"), scan)
        self.assertEqual([p.attr for p in active], ["copilot.lua"])

    def test_scan_repo_collects_pkgs_refs_and_unversioned_entries_are_counted(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            (root / "hosts/desktop").mkdir(parents=True)
            (root / "hosts/desktop/system.nix").write_text(
                'ExecStart = "${lib.getExe pkgs.xmrig} ${pkgs.optimized.pipewire}";\n'
            )
            scan = outdated.scan_repo(root)
        self.assertIn(["xmrig"], scan.pkgs_paths)
        self.assertIn(["optimized"], scan.pkgs_paths)
        self.assertIn(["optimized", "pipewire"], scan.pkgs_paths)

        fake_raw = [
            {"name": "xmrig-6.26.0", "pname": "xmrig", "version": "6.26.0", "attr": "xmrig"},
            {"name": "ctx", "pname": None, "version": None, "attr": "ctx"},
            {"name": "ctx", "pname": None, "version": None, "attr": "ctx"},
            {"name": "sddm-theme", "pname": None, "version": None, "attr": "sddm-theme"},
        ]
        with patch.object(outdated, "run_json", side_effect=[["ctx"], fake_raw]):
            pkgs, unversioned = outdated.evaluate_packages(".", [["xmrig"]])
        self.assertEqual([p["pname"] for p in pkgs], ["xmrig"])
        self.assertEqual(unversioned, 2)

        report = outdated.Report(checked_count=1, unversioned_count=unversioned)
        self.assertIn("2 unversioned", outdated.render_report(report, {}))

    def test_github_pagination_cap_marks_package_unchecked(self):
        pkg = make_pkg(pname="busy", attr="busy", version="1.0.0", repo=("owner", "busy"))
        info = {
            "releases": [
                {"tagName": "v2.0.0-nightly.1", "date": "2026-12-24", "isPrerelease": True, "isDraft": False}
            ],
            "rel_page": {"hasNextPage": True, "endCursor": "c0"},
            "refs": [],
            "ref_page": {"hasNextPage": False, "endCursor": None},
            "head": None,
            "head_date": "",
            "matched": {"1.0.0": [("v1.0.0", "2026-01-01")]},
        }
        next_page = {
            "r": {
                "releases": {
                    "pageInfo": {"hasNextPage": True, "endCursor": "c_next"},
                    "nodes": [
                        {
                            "tagName": "v2.0.0-nightly.0",
                            "publishedAt": "2026-12-23T00:00:00Z",
                            "createdAt": "2026-12-23T00:00:00Z",
                            "isPrerelease": True,
                            "isDraft": False,
                        }
                    ],
                }
            }
        }
        report = outdated.Report(checked_count=1)
        with (
            patch.object(outdated, "fetch_github", return_value=({("owner", "busy"): info}, {})),
            patch.object(outdated, "gh_graphql", return_value=(next_page, {})),
        ):
            outdated.check_packages([pkg], dt.date(2026, 12, 24), report)

        self.assertEqual(report.current_count, 0)
        self.assertEqual(report.held_back, [])
        self.assertEqual(len(report.nix_unchecked), 1)
        self.assertIn("pagination limit", report.nix_unchecked[0].reason)

    def test_gh_graphql_handles_partial_errors_and_raises_without_data(self):
        partial = subprocess.CompletedProcess(
            args=["gh"],
            returncode=1,
            stdout=json.dumps(
                {
                    "data": {"r0": {"defaultBranchRef": None}, "r1": None},
                    "errors": [{"path": ["r1"], "message": "Could not resolve to a Repository"}],
                }
            ),
            stderr="gh: Could not resolve to a Repository",
        )
        with patch.object(subprocess, "run", return_value=partial):
            data, errs = outdated.gh_graphql("{ r0: ... r1: ... }")
        self.assertIn("r0", data)
        self.assertIsNone(data["r1"])
        self.assertEqual(errs, {"r1": "Could not resolve to a Repository"})

        fatal = subprocess.CompletedProcess(
            args=["gh"],
            returncode=1,
            stdout="",
            stderr="HTTP 401: Bad credentials",
        )
        with patch.object(subprocess, "run", return_value=fatal), self.assertRaises(RuntimeError):
            outdated.gh_graphql("{ viewer { login } }")

        no_data = subprocess.CompletedProcess(
            args=["gh"],
            returncode=1,
            stdout=json.dumps({"data": None, "errors": [{"message": "API rate limit exceeded"}]}),
            stderr="",
        )
        with patch.object(subprocess, "run", return_value=no_data), self.assertRaises(RuntimeError):
            outdated.gh_graphql("{ viewer { login } }")

    def test_crate_index_url(self):
        self.assertEqual(outdated.crate_index_url("a"), "https://index.crates.io/1/a")
        self.assertEqual(outdated.crate_index_url("cc"), "https://index.crates.io/2/cc")
        self.assertEqual(outdated.crate_index_url("syn"), "https://index.crates.io/3/s/syn")
        self.assertEqual(outdated.crate_index_url("Serde_JSON"), "https://index.crates.io/se/rd/serde_json")

    def test_report_exit_code(self):
        clean = outdated.Report(
            held_back=[outdated.Finding("ruff", "0.17.4", "0.17.8", days=42)],
            recent=[outdated.Finding("codex", "0.177.4", "0.180.0", days=4)],
            nix_unchecked=[outdated.Unchecked("discord", "1.0.173", "no upstream releases")],
            no_upstream=["comic-code"],
        )
        self.assertEqual(clean.exit_code, 0)
        self.assertEqual(
            outdated.Report(repo_behind=[outdated.Finding("serde", "1.0", "1.1", kind="crate")]).exit_code,
            1,
        )
        self.assertEqual(
            outdated.Report(repo_unchecked=[outdated.Unchecked("foo", "1.0", "err")]).exit_code,
            1,
        )
        for days, code in ((0, 0), (1, 1)):
            moved = outdated.Finding("nixpkgs-master", "52e9b487f7", "ed7501743a", days=days, kind="input")
            self.assertEqual(outdated.Report(repo_behind=[moved]).exit_code, code)


if __name__ == "__main__":
    unittest.main()
