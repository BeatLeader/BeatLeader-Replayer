"""THIRD-PARTY-NOTICES.txt for a build of bsr-app: the platform's preamble (crates/bsr-app/notices/<os>.txt), Teko's
OFL text, the crates compiled into the program for the given targets with their licence expressions and repositories,
then the licence files those crates ship, each distinct text once.

    python tools/notices.py <out.txt> <preamble.txt> <version> <target triple>... [--appendix FILE] [--appimage NAME]

<version>: the app's version as it reports it ("0.1.0 test 7"), put in the preamble's {version}. --appendix: a text
added at the end, its {appimage} replaced by --appimage. LF when every target is Linux, CRLF otherwise.
"""
import argparse
import json
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PREFIXES = ("license", "licence", "copying", "notice", "unlicense", "copyright")
MIT = """Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the Software without restriction, including without limitation the
rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit
persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the
Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE
WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE."""
ZLIB = """This software is provided 'as-is', without any express or implied warranty. In no event will the authors be held
liable for any damages arising from the use of this software.

Permission is granted to anyone to use this software for any purpose, including commercial applications, and to alter
it and redistribute it freely, subject to the following restrictions:

1. The origin of this software must not be misrepresented; you must not claim that you wrote the original software. If
   you use this software in a product, an acknowledgment in the product documentation would be appreciated but is not
   required.
2. Altered source versions must be plainly marked as such, and must not be misrepresented as being the original
   software.
3. This notice may not be removed or altered from any source distribution."""


def cargo(*args):
    return subprocess.run(["cargo", *args], cwd=ROOT, capture_output=True, check=True).stdout


def reached(triples):
    """bsr-app's normal dependencies for these targets, the workspace's own crates left out."""
    packages, reach, members = {}, set(), set()
    for triple in triples:
        meta = json.loads(cargo("metadata", "--format-version", "1", "--locked", "--filter-platform", triple))
        members |= set(meta["workspace_members"])
        for p in meta["packages"]:
            packages[p["id"]] = p
        nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
        app = next(i for i in meta["workspace_members"] if packages[i]["name"] == "bsr-app")
        todo, seen = [app], {app}
        while todo:
            for d in nodes[todo.pop()]["deps"]:
                if any(k["kind"] is None for k in d["dep_kinds"]) and d["pkg"] not in seen:
                    seen.add(d["pkg"])
                    todo.append(d["pkg"])
        reach |= seen
    # cargo metadata resolves features for the whole workspace, so it also reaches optional dependencies that only
    # another target turns on: keep what cargo tree builds for these targets
    built = set()
    for triple in triples:
        tree = cargo("tree", "--locked", "-p", "bsr-app", "--target", triple, "-e", "normal", "--prefix", "none",
                     "--format", "{p}").decode("utf-8")
        for line in tree.splitlines():
            parts = line.split()
            if len(parts) >= 2 and parts[1].startswith("v"):
                built.add((parts[0], parts[1][1:]))
    crates = (packages[i] for i in reach if i not in members)
    return sorted((p for p in crates if (p["name"], p["version"]) in built), key=lambda p: (p["name"], p["version"]))


def licence_texts(crates):
    texts, missing = {}, []
    for p in crates:
        folder = Path(p["manifest_path"]).parent
        files = sorted(f for f in folder.iterdir() if f.is_file() and f.name.lower().startswith(PREFIXES))
        if p.get("license_file"):
            lf = (folder / p["license_file"]).resolve()
            if lf.is_file() and lf not in [f.resolve() for f in files]:
                files.append(lf)
        if not files:
            missing.append(p)
        for f in files:
            t = f.read_text("utf-8", errors="replace").replace("\r\n", "\n").strip()
            texts.setdefault(t, []).append(f"{p['name']} {p['version']} ({f.name})")
    return texts, missing


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("out", type=Path)
    ap.add_argument("preamble", type=Path)
    ap.add_argument("version")
    ap.add_argument("triples", nargs="+")
    ap.add_argument("--appendix", type=Path)
    ap.add_argument("--appimage", default="")
    a = ap.parse_args()

    crates = reached(a.triples)
    texts, missing = licence_texts(crates)
    preamble = a.preamble.read_text("utf-8").replace("\r\n", "\n").rstrip().replace("{version}", a.version)
    ofl = (ROOT / "web/assets/fonts/Teko-OFL.txt").read_text("utf-8").replace("\r\n", "\n").strip()
    lines = [preamble, "", ofl, "", "=" * 100,
             f"RUST CRATES IN THE PROGRAM ({len(crates)}; targets {', '.join(a.triples)})", "=" * 100, ""]
    for p in crates:
        kind = " [proc-macro: build time only]" if any("proc-macro" in t["kind"] for t in p["targets"]) else ""
        repo = f" - {p['repository']}" if p.get("repository") else ""
        lines.append(f"{p['name']} {p['version']}: {p.get('license') or '(no licence field)'}{repo}{kind}")
    if missing:
        lines += ["", "Published without a licence file (their licence expression and authors as declared; the standard texts",
                  "of their licences follow: MIT and Zlib here, Apache-2.0 as shipped by the crates further below):"]
        for p in missing:
            authors = ", ".join(p.get("authors") or []) or "no authors listed"
            lines.append(f"  {p['name']} {p['version']}: {p.get('license')}; {authors}")
        lines += ["", "MIT License", "", "Copyright (c) the authors of each crate named above", "", MIT, "", "zlib License",
                  "", ZLIB]
    lines += ["", "=" * 100, f"LICENCE TEXTS ({len(texts)} distinct)", "=" * 100]
    for t, who in sorted(texts.items(), key=lambda kv: kv[1][0]):
        lines += ["", "-" * 100, "Shipped by: " + ", ".join(who), "-" * 100, "", t]
    if a.appendix:
        appendix = a.appendix.read_text("utf-8").replace("\r\n", "\n").rstrip().replace("{appimage}", a.appimage)
        lines += ["", appendix]
    text = "\n".join(lines) + "\n"
    if not all("linux" in t for t in a.triples):
        text = text.replace("\n", "\r\n")
    a.out.write_bytes(text.encode("utf-8"))
    print(f"{a.out}: {len(crates)} crates, {len(texts)} texts, {len(missing)} without a file, {len(text)} characters")


if __name__ == "__main__":
    main()
