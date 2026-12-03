"""Parity table: bsr-shot over a list of pcref pair dirs, against the game's and the JS player's PNGs of each pair.

    python tools/m9_table.py --pairs <list file> --out <dir> [--only env-cat,...] [--bin target/release/bsr-shot.exe]

<list file>: one pair dir name per line (under CMP). Run from the repo root (bsr-shot reads web/envs). Writes
<out>/<pair>/shot-<k>.png, <out>/<pair>/log.txt, <out>/table.json and <out>/table.txt (pairs sorted by ours - JS, mean
|d| vs the game in 8-bit units). bsr-shot PIDs go to <out>/pids.txt; a file <out>/STOP ends the run between pairs.
Pairs whose log.txt has a mean line are not rendered again (pass a new --out for a fresh table).
"""

import argparse
import json
import os
import re
import subprocess
import sys
import time

CMP = r"D:\bsq-perf\pcref\webparity\cmp"
SHOT = re.compile(r"^shot (\d+) t ([\d.]+) pose ([^:]*): vs game ([\d.na]+)\s+vs JS ([\d.na]+)\s+\(JS vs game ([\d.na]+)\)")
MEAN = re.compile(r"^mean vs game ([\d.na]+), JS vs game ([\d.na]+)")


def parse(log):
    shots, mean = [], None
    for line in log.splitlines():
        m = SHOT.match(line)
        if m:
            shots.append({"shot": int(m[1]), "t": float(m[2]), "pose": m[3], "ours": float(m[4]), "js": float(m[6])})
        m = MEAN.match(line)
        if m:
            mean = (float(m[1]), float(m[2]))
    return shots, mean


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--pairs", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--only")
    ap.add_argument("--bin", default=os.path.join("target", "release", "bsr-shot.exe"))
    a = ap.parse_args()
    pairs = [l.strip() for l in open(a.pairs, encoding="utf8") if l.strip()]
    if a.only:
        keep = a.only.split(",")
        pairs = [p for p in pairs if p.rsplit("-", 2)[0] in keep]
    os.makedirs(a.out, exist_ok=True)
    rows = []
    for i, p in enumerate(pairs):
        if os.path.exists(os.path.join(a.out, "STOP")):
            print("STOP file: ending before", p)
            break
        d = os.path.join(a.out, p)
        log_path = os.path.join(d, "log.txt")
        log = open(log_path, encoding="utf8").read() if os.path.exists(log_path) else ""
        if not re.search(r"(?m)^mean vs game", log):
            os.makedirs(d, exist_ok=True)
            t0 = time.time()
            proc = subprocess.Popen([a.bin, "--pair", os.path.join(CMP, p), "--out", d], stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
            with open(os.path.join(a.out, "pids.txt"), "a", encoding="utf8") as f:
                f.write(f"{proc.pid} {p}\n")
            out, _ = proc.communicate()
            log = out.decode("utf8", "replace")
            open(log_path, "w", encoding="utf8").write(log)
            print(f"[{i + 1}/{len(pairs)}] {p}: exit {proc.returncode}, {time.time() - t0:.0f} s", flush=True)
        shots, mean = parse(log)
        env, cat = p.rsplit("-", 2)[0].rsplit("-", 1)
        rows.append({"pair": p, "env": env, "category": cat, "ours": mean[0] if mean else None, "js": mean[1] if mean else None, "shots": shots})
    json.dump(rows, open(os.path.join(a.out, "table.json"), "w", encoding="utf8"), indent=1)
    done = [r for r in rows if r["ours"] is not None]
    failed = [r["pair"] for r in rows if r["ours"] is None]

    def med(v):
        v = sorted(v)
        return v[len(v) // 2] if v else float("nan")

    lines = [
        f"pairs {len(done)} / {len(rows)} (failed: {', '.join(failed) or 'none'})",
        f"pair mean |d| vs game: ours median {med([r['ours'] for r in done]):.2f} mean {sum(r['ours'] for r in done) / max(1, len(done)):.3f}; "
        f"JS median {med([r['js'] for r in done]):.2f} mean {sum(r['js'] for r in done) / max(1, len(done)):.3f}",
        f"pairs at or below JS (+0.02): {sum(1 for r in done if r['ours'] <= r['js'] + 0.02)}",
        "",
        f"{'pair':<44} {'ours':>7} {'JS':>7} {'gap':>7}  worst shot (ours / JS)",
    ]
    for r in sorted(done, key=lambda r: r["js"] - r["ours"]):
        w = max(r["shots"], key=lambda s: s["ours"] - s["js"]) if r["shots"] else None
        ws = f"{w['shot']} t {w['t']:.2f}: {w['ours']:.2f} / {w['js']:.2f}" if w else ""
        lines.append(f"{r['pair']:<44} {r['ours']:7.2f} {r['js']:7.2f} {r['ours'] - r['js']:7.2f}  {ws}")
    open(os.path.join(a.out, "table.txt"), "w", encoding="utf8").write("\n".join(lines) + "\n")
    print("\n".join(lines[:4]))


if __name__ == "__main__":
    sys.exit(main())
