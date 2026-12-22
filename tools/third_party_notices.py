#!/usr/bin/env python3
"""Generate THIRD-PARTY-NOTICES.md for the plumb-cli binary.

Run from the repository root (the directory holding the workspace Cargo.toml):

    python3 tools/third_party_notices.py [--metadata FILE] [--out FILE] [--summary FILE]

  --metadata FILE  JSON from `cargo metadata --format-version 1 --locked`.
                   If omitted, cargo is run with exactly those arguments.
  --out FILE       Output Markdown path (default: ./THIRD-PARTY-NOTICES.md).
  --summary FILE   Optional path for a machine-readable summary (JSON).

What is included
  * The crates that `cargo tree -p plumb-cli -e normal --target all --prefix none
    --locked` lists: the normal dependencies that the binary is built from, with
    every target and platform taken, so target-specific (e.g. Windows-only)
    dependencies are included. Crates that only sit in Cargo.lock (such as a
    crate that no normal dependency of plumb-cli reaches) are not listed.
    Dev-only and build-only edges are not walked.
  * Workspace crates (the plumb-* path packages) are skipped.

Exit status
  0  success
  1  a crate ships no licence text (no licence file in its package, and it is
     not listed in LICENCE_TEXT_EXEMPTIONS below; the crate names are printed to
     stderr), cargo tree or cargo metadata fails, or the input is malformed.

Output is deterministic: crates, licence texts and NOTICE files are sorted,
and no timestamps are written.
"""

import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
from collections import Counter, defaultdict

ROOT_PACKAGE = "plumb-cli"

# Crates that may ship without a licence text (v0.5.0). Key: the crate name.
# Value: why the crate is allowed to go without one, in plain English. Every
# crate linked into the binary must ship a licence file unless it is listed
# here. The table is empty today: every crate in the binary ships one.
LICENCE_TEXT_EXEMPTIONS = {}

# File names (at the root of a crate's package directory) that count as
# licence texts or NOTICE files. Matched case-insensitively.
LICENCE_RE = re.compile(
    r"^(un)?licen[cs]e([-._].*)?$|^copying([-._].*)?$|^copyright([-._].*)?$",
    re.IGNORECASE,
)
NOTICE_RE = re.compile(r"^notice([-._].*)?$", re.IGNORECASE)

# SPDX identifiers treated as permissive for the report. Anything else is
# flagged for manual review.
PERMISSIVE_IDS = {
    "0BSD", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "BSL-1.0", "CC0-1.0",
    "ISC", "MIT", "Unicode-3.0", "Unicode-DFS-2016", "Unlicense", "Zlib",
}


def die(msg):
    sys.stderr.write("third_party_notices.py: error: " + msg + "\n")
    sys.exit(1)


def load_metadata(path):
    if path is None:
        try:
            proc = subprocess.run(
                ["cargo", "metadata", "--format-version", "1", "--locked"],
                stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=False,
            )
        except OSError as exc:
            die("cannot run cargo: %s" % exc)
        if proc.returncode != 0:
            die("cargo metadata failed (exit %d): %s" % (
                proc.returncode, proc.stderr.decode("utf-8", "replace").strip()))
        raw = proc.stdout
    else:
        try:
            with open(path, "rb") as fh:
                raw = fh.read()
        except OSError as exc:
            die("cannot read metadata file: %s" % exc)
    try:
        return json.loads(raw.decode("utf-8"))
    except (ValueError, UnicodeDecodeError) as exc:
        die("metadata is not valid JSON: %s" % exc)


def load_tree():
    """Return the text of `cargo tree` for the normal dependencies of ROOT_PACKAGE."""
    # Colour is turned off by name, because CARGO_TERM_COLOR may ask for it.
    command = ["cargo", "tree", "-p", ROOT_PACKAGE, "-e", "normal", "--target", "all",
               "--prefix", "none", "--locked", "--color", "never"]
    try:
        proc = subprocess.run(command, stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=False)
    except OSError as exc:
        die("cannot run cargo: %s" % exc)
    if proc.returncode != 0:
        die("cargo tree failed (exit %d): %s" % (
            proc.returncode, proc.stderr.decode("utf-8", "replace").strip()))
    return proc.stdout.decode("utf-8", "replace")


# One line of `cargo tree --prefix none`: "name vVERSION", then any number of
# parenthesised marks: "(*)" (seen before), "(proc-macro)", or a source path.
TREE_LINE_RE = re.compile(r"^(\S+) v(\S+)(?: \([^()]*\))*$")


def normal_closure(meta, tree):
    """Return the third-party package ids that `cargo tree` lists, and the packages by id.

    The ids are matched to cargo metadata by name and version. Workspace
    crates (the plumb-* path packages) are left out.
    """
    packages = {p["id"]: p for p in meta["packages"]}
    workspace = set(meta["workspace_members"])

    roots = [p["id"] for p in meta["packages"]
             if p["name"] == ROOT_PACKAGE and p["id"] in workspace]
    if len(roots) != 1:
        die("expected exactly one workspace package named %s, found %d"
            % (ROOT_PACKAGE, len(roots)))

    by_name = defaultdict(list)
    for pid, p in packages.items():
        by_name[(p["name"], p["version"])].append(pid)

    third = set()
    for lineno, line in enumerate(tree.splitlines(), 1):
        if not line.strip():
            continue
        match = TREE_LINE_RE.match(line)
        if match is None:
            die("cargo tree line %d is not 'name vVERSION': %r" % (lineno, line))
        name, version = match.group(1), match.group(2)
        candidates = by_name.get((name, version), [])
        if not candidates:
            die("cargo tree lists %s %s, which cargo metadata does not" % (name, version))
        if all(pid in workspace for pid in candidates):
            continue
        third_ids = [pid for pid in candidates if pid not in workspace]
        if len(third_ids) != 1:
            die("%s %s matches %d packages in cargo metadata" % (name, version, len(third_ids)))
        third.add(third_ids[0])
    if not third:
        die("cargo tree lists no third-party crate")
    return sorted(third, key=lambda i: (packages[i]["name"], packages[i]["version"], i)), packages


def read_text(path):
    with open(path, "rb") as fh:
        data = fh.read()
    try:
        return data.decode("utf-8")
    except UnicodeDecodeError:
        return data.decode("utf-8", "replace")


def scan_package_dir(pkg):
    """Return (licence_files, notice_files, stray_files) for one package.

    licence_files / notice_files: sorted list of (filename, text).
    stray_files: licence/notice-looking files found below the package root,
    reported as a warning only.
    """
    pkg_dir = os.path.dirname(pkg["manifest_path"])
    if not os.path.isdir(pkg_dir):
        die("source directory missing for %s %s: %s" % (pkg["name"], pkg["version"], pkg_dir))

    licence, notice = [], []
    for name in sorted(os.listdir(pkg_dir)):
        full = os.path.join(pkg_dir, name)
        if not os.path.isfile(full):
            continue
        if LICENCE_RE.match(name):
            licence.append((name, read_text(full)))
        elif NOTICE_RE.match(name):
            notice.append((name, read_text(full)))

    stray = []
    for dirpath, dirnames, filenames in os.walk(pkg_dir):
        dirnames.sort()
        if os.path.abspath(dirpath) == os.path.abspath(pkg_dir):
            continue
        for name in sorted(filenames):
            if LICENCE_RE.match(name) or NOTICE_RE.match(name):
                stray.append(os.path.relpath(os.path.join(dirpath, name), pkg_dir))
    return licence, notice, stray


# --- SPDX-style expression evaluation (for the permissive check only) ------

_TOKEN_RE = re.compile(r"\(|\)|/|[^\s()/]+")


def _parse_expr(expr):
    tokens = _TOKEN_RE.findall(expr)
    pos = [0]

    def peek():
        return tokens[pos[0]] if pos[0] < len(tokens) else None

    def take():
        tok = tokens[pos[0]]
        pos[0] += 1
        return tok

    def primary():
        tok = peek()
        if tok is None:
            raise ValueError("unexpected end of expression")
        if tok == "(":
            take()
            node = disj()
            if peek() != ")":
                raise ValueError("missing )")
            take()
            return node
        take()
        if tok.upper() == "WITH":
            raise ValueError("WITH without licence")
        return ("id", tok)

    def conj():
        node = primary()
        while peek() is not None and peek().upper() == "AND":
            take()
            node = ("and", node, primary())
        return node

    def disj():
        node = conj()
        while peek() is not None and (peek() == "/" or peek().upper() == "OR"):
            take()
            node = ("or", node, conj())
        return node

    tree = disj()
    if pos[0] != len(tokens):
        raise ValueError("trailing tokens")
    return tree


def _eval_permissive(node):
    if node[0] == "id":
        return node[1] in PERMISSIVE_IDS
    if node[0] == "and":
        return _eval_permissive(node[1]) and _eval_permissive(node[2])
    return _eval_permissive(node[1]) or _eval_permissive(node[2])


def is_permissive(expr):
    try:
        return _eval_permissive(_parse_expr(expr))
    except (ValueError, IndexError):
        return False


# --- Markdown helpers -------------------------------------------------------

def fence_for(text):
    longest = max([len(m.group(0)) for m in re.finditer(r"`+", text)] or [0])
    return "`" * max(3, longest + 1)


def md_cell(text):
    return text.replace("|", "\\|").replace("\n", " ")


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--metadata", help="saved `cargo metadata` JSON")
    ap.add_argument("--out", default="THIRD-PARTY-NOTICES.md")
    ap.add_argument("--summary", help="write a JSON summary to this path")
    args = ap.parse_args()

    if not os.path.isfile("Cargo.toml"):
        die("run this script from the repository root (no Cargo.toml in %s)" % os.getcwd())

    meta = load_metadata(args.metadata)
    try:
        closure, packages = normal_closure(meta, load_tree())
    except (KeyError, TypeError) as exc:
        die("metadata is missing an expected field: %s" % exc)

    rows = []          # one per crate
    texts = defaultdict(list)   # sha256 -> [(crate, version, filename)]
    text_body = {}              # sha256 -> text
    notices = []                # (crate, version, filename, text)
    stray_all = []
    problems = []

    for pid in closure:
        pkg = packages[pid]
        name, version = pkg["name"], pkg["version"]
        licence_field = (pkg.get("license") or "").strip()
        licence_files, notice_files, stray = scan_package_dir(pkg)
        if stray:
            stray_all.append((name, version, stray))

        declared_file = pkg.get("license_file")
        if not licence_files and name not in LICENCE_TEXT_EXEMPTIONS:
            problems.append("%s %s" % (name, version))
            continue

        for fname, body in licence_files:
            digest = hashlib.sha256(body.encode("utf-8")).hexdigest()
            texts[digest].append((name, version, fname))
            text_body[digest] = body
        for fname, body in notice_files:
            notices.append((name, version, fname, body))

        rows.append({
            "name": name,
            "version": version,
            "licence": licence_field or "(none declared; see licence file)",
            "repository": (pkg.get("repository") or "").strip(),
            "declared_license_file": declared_file,
            "licence_files": [f for f, _ in licence_files],
            "notice_files": [f for f, _ in notice_files],
            "permissive": is_permissive(licence_field) if licence_field else None,
        })

    if problems:
        for p in problems:
            sys.stderr.write("third_party_notices.py: error: crate %s ships no licence text "
                             "(no licence file in its package); add it to "
                             "LICENCE_TEXT_EXEMPTIONS with a reason if that is right\n" % p)
        sys.exit(1)

    rows.sort(key=lambda r: (r["name"], r["version"]))
    notices.sort(key=lambda t: (t[0], t[1], t[2]))

    # Licence texts ordered by the first crate that carries them.
    groups = sorted(texts.items(), key=lambda kv: sorted(kv[1])[0])

    out = []
    w = out.append
    w("# Third-party notices for plumb-cli")
    w("")
    w("This file lists the third-party Rust crates linked into the `plumb-cli` binary")
    w("(normal dependencies of the `plumb-cli` package, all targets and platforms),")
    w("with their licence expressions, and reproduces the licence texts and NOTICE")
    w("files that ship with them.")
    w("")
    w("Generated by `tools/third_party_notices.py` from `cargo tree` and `cargo metadata`, both with `--locked`.")
    w("Regenerate with: `python3 tools/third_party_notices.py` from the repository root.")
    w("")
    w("## 1. Crates")
    w("")
    w("| Crate | Version | Licence | Repository |")
    w("|---|---|---|---|")
    for r in rows:
        w("| %s | %s | %s | %s |" % (md_cell(r["name"]), md_cell(r["version"]),
                                   md_cell(r["licence"]), md_cell(r["repository"])))
    w("")
    w("## 2. Licence texts")
    w("")
    w("Each distinct licence file text is printed once. Under each heading, 'Applies to' lists the crates that carry it.")
    w("")
    for idx, (digest, entries) in enumerate(groups, 1):
        body = text_body[digest].rstrip("\n")
        crates = sorted({"%s %s" % (n, v) for n, v, _ in entries})
        files = sorted({f for _, _, f in entries})
        w("### 2.%d Licence text (file name(s): %s)" % (idx, ", ".join(files)))
        w("")
        w("Applies to: " + ", ".join(crates))
        w("")
        fence = fence_for(body)
        w(fence)
        w(body)
        w(fence)
        w("")
    w("## 3. NOTICE files")
    w("")
    if not notices:
        w("No crate in this dependency set ships a NOTICE file.")
        w("")
    for name, version, fname, body in notices:
        body = body.rstrip("\n")
        w("### 3.%s %s: %s" % (name, version, fname))
        w("")
        fence = fence_for(body)
        w(fence)
        w(body)
        w(fence)
        w("")

    text = "\n".join(out).rstrip("\n") + "\n"
    with open(args.out, "w", encoding="utf-8", newline="\n") as fh:
        fh.write(text)

    # Summary for REPORT.md (stdout only, deterministic).
    hist = Counter(r["licence"] for r in rows)
    nonperm = [r for r in rows if r["permissive"] is False or r["permissive"] is None]
    no_file = [r for r in rows if not r["licence_files"]]
    summary = {
        "crates": len(rows),
        "licence_histogram": sorted(hist.items(), key=lambda kv: (-kv[1], kv[0])),
        "non_permissive": [(r["name"], r["version"], r["licence"]) for r in nonperm],
        "no_licence_file": [(r["name"], r["version"], r["licence"]) for r in no_file],
        "licence_text_groups": len(groups),
        "notice_files": [(n, v, f) for n, v, f, _ in notices],
        "stray_licence_files": stray_all,
        "bytes_written": len(text.encode("utf-8")),
    }
    if args.summary:
        with open(args.summary, "w", encoding="utf-8", newline="\n") as fh:
            json.dump(summary, fh, indent=2, sort_keys=True)
            fh.write("\n")
    print(json.dumps(summary, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
