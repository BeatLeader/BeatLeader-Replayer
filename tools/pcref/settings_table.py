"""Parity table for viewer settings and map mods with a game counterpart: bsr-shot over capture pairs taken with
tools/pcref/capture.py (a game setting / mod per pair), each rendered with the matching bsr-shot flags, against the game,
next to its default-settings twin.

    python tools/pcref/settings_table.py --cases cases.json --out <dir> --gpu-lock <file> [--bin <bsr-shot.exe>]
        [--vivify-bin <bsr-shot.exe built with --features vivify>] [--only name,...] [--sheets-only]

cases.json: a list of {"name", "group", "pair" (a dir under CMP), "flags" (bsr-shot args), "twin" (the case with the
same map, times and default settings, or null), "bin" ("vivify" = --vivify-bin)}. Run from the repo root (bsr-shot reads
web/envs). Per case: <out>/<name>/shot-<k>.png + log.txt, each run alone under the GPU lock (--gpu-lock file:
"free" -> "busy <worker> <time>" -> "free"), its PID appended to <out>/pids.txt; a file <out>/STOP ends the run between
cases; a case whose log.txt holds a mean line is not rendered again (pass a new --out for a fresh table). Measure: mean
per-pixel |difference| over r, g, b in 8-bit units (bsr-shot's "vs game").

Columns (table.txt / table.json), means over the case's shots:
  ours      ours vs the game, this setting
  twin      the twin's ours vs game (default settings, same map / times)
  fx gap    ours vs game minus the twin's: what this setting adds to the default error
  game fx   the setting's effect in the game: game(setting) vs game(twin), same shot
  our fx    the setting's effect in ours: ours(setting) vs ours(twin)
  JS        n/a: the JS player has no renders of these pairs
Contact sheets: <out>/sheets/<group>.jpg, per case and shot game | ours | |ours - game| x 3.
Needs numpy + PIL (D:/bsq-perf/pcref/venv/Scripts/python.exe).
"""
import argparse
import datetime
import json
import os
import re
import subprocess
import sys
import time

import numpy as np
from PIL import Image, ImageDraw

CMP = r"D:\bsq-perf\pcref\webparity\cmp"
SHOT = re.compile(r"^shot (\d+) t ([\d.]+) pose ([^:]*): vs game ([\d.na]+)")
MEAN = re.compile(r"^mean vs game ([\d.na]+)")


def gpu_lock_take(path, worker="pcref1"):
    while True:
        try:
            cur = open(path, encoding="utf-8").read().strip()
        except OSError:
            cur = "free"
        stale = False
        m = re.match(r"busy \S+ (\S+)", cur)
        if m:
            try:
                stale = time.time() - datetime.datetime.fromisoformat(m.group(1)).timestamp() > 600
            except ValueError:
                pass
        if cur == "free" or stale:
            mine = f"busy {worker} {datetime.datetime.now().astimezone().isoformat(timespec='seconds')}"
            open(path, "w", encoding="utf-8").write(mine)
            time.sleep(1)
            if open(path, encoding="utf-8").read().strip() == mine:
                return mine
        time.sleep(3)


def gpu_lock_free(path, mine):
    if open(path, encoding="utf-8").read().strip() == mine:
        open(path, "w", encoding="utf-8").write("free")


def parse(log):
    shots, mean = [], None
    for line in log.splitlines():
        m = SHOT.match(line)
        if m:
            shots.append({"shot": int(m[1]), "t": float(m[2]), "pose": m[3], "ours": float(m[4])})
        m = MEAN.match(line)
        if m:
            mean = float(m[1])
    return shots, mean


def game_shots(pair):
    s = json.load(open(os.path.join(CMP, pair, "summary.json"), encoding="utf-8"))
    run = s["gameRun"]
    cap = [f for f in os.listdir(run) if f.endswith(".captures.json")][0]
    shots = json.load(open(os.path.join(run, cap), encoding="utf-8"))["shots"]
    return [os.path.join(run, x["file"]) for x in shots], shots


def load(p):
    return np.asarray(Image.open(p).convert("RGB"), dtype=np.int16)


def mean_d(a, b):
    return float(np.abs(a - b).mean())


def main():
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    ap = argparse.ArgumentParser()
    ap.add_argument("--cases", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--gpu-lock", required=True)
    ap.add_argument("--bin", default=os.path.join("target", "release", "bsr-shot.exe"))
    ap.add_argument("--vivify-bin")
    ap.add_argument("--only")
    ap.add_argument("--sheets-only", action="store_true")
    # --pause after each release: another worker's chance to take the GPU lock
    ap.add_argument("--worker", default="pcref1")
    ap.add_argument("--pause", type=float, default=0.0)
    a = ap.parse_args()
    cases = json.load(open(a.cases, encoding="utf-8"))
    by_name = {c["name"]: c for c in cases}
    os.makedirs(a.out, exist_ok=True)
    todo = [c for c in cases if not a.only or c["name"] in a.only.split(",")]
    for i, c in enumerate(todo):
        if os.path.exists(os.path.join(a.out, "STOP")):
            print("STOP file: ending before", c["name"])
            break
        d = os.path.join(a.out, c["name"])
        log_path = os.path.join(d, "log.txt")
        log = open(log_path, encoding="utf8").read() if os.path.exists(log_path) else ""
        if a.sheets_only or re.search(r"(?m)^mean vs game", log):
            continue
        os.makedirs(d, exist_ok=True)
        exe = a.vivify_bin if c.get("bin") == "vivify" else a.bin
        cmd = [exe, "--pair", os.path.join(CMP, c["pair"]), "--out", d] + c.get("flags", [])
        mine = gpu_lock_take(a.gpu_lock, a.worker)
        try:
            t0 = time.time()
            proc = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
            with open(os.path.join(a.out, "pids.txt"), "a", encoding="utf8") as f:
                f.write(f"{datetime.datetime.now().isoformat(timespec='seconds')} {proc.pid} {c['name']} {' '.join(cmd)}\n")
            out, _ = proc.communicate()
        finally:
            gpu_lock_free(a.gpu_lock, mine)
        log = out.decode("utf8", "replace")
        open(log_path, "w", encoding="utf8").write(log)
        print(f"[{i + 1}/{len(todo)}] {c['name']}: exit {proc.returncode}, {time.time() - t0:.0f} s", flush=True)
        time.sleep(a.pause)

    rows = []
    for c in cases:
        d = os.path.join(a.out, c["name"])
        log_path = os.path.join(d, "log.txt")
        log = open(log_path, encoding="utf8").read() if os.path.exists(log_path) else ""
        shots, mean = parse(log)
        row = {"name": c["name"], "group": c["group"], "pair": c["pair"], "flags": c.get("flags", []), "twin": c.get("twin"),
               "ours": mean, "shots": shots}
        tw = by_name.get(c.get("twin") or "")
        if tw and mean is not None:
            gp, _ = game_shots(c["pair"])
            tgp, _ = game_shots(tw["pair"])
            tdir = os.path.join(a.out, tw["name"])
            gfx, ofx = [], []
            for s in shots:
                n = s["shot"]
                ours = os.path.join(d, f"shot-{n}.png")
                tours = os.path.join(tdir, f"shot-{n}.png")
                # a twin on the same pair (e.g. a render without a mod) has no game effect of its own
                if n - 1 < len(gp) and n - 1 < len(tgp) and tw["pair"] != c["pair"]:
                    g, tg = load(gp[n - 1]), load(tgp[n - 1])
                    s["gameFx"] = round(mean_d(g, tg), 3)
                    gfx.append(s["gameFx"])
                if os.path.exists(ours) and os.path.exists(tours):
                    s["ourFx"] = round(mean_d(load(ours), load(tours)), 3)
                    ofx.append(s["ourFx"])
            _, tmean = parse(open(os.path.join(tdir, "log.txt"), encoding="utf8").read()) if os.path.exists(os.path.join(tdir, "log.txt")) else (None, None)
            row["twinOurs"] = tmean
            row["gameFx"] = round(sum(gfx) / len(gfx), 3) if gfx else None
            row["ourFx"] = round(sum(ofx) / len(ofx), 3) if ofx else None
        rows.append(row)
    json.dump(rows, open(os.path.join(a.out, "table.json"), "w", encoding="utf8"), indent=1)

    def f(v):
        return f"{v:7.2f}" if isinstance(v, (int, float)) else f"{'n/a':>7}"

    lines = [f"{'case':<34} {'group':<18} {'ours':>7} {'twin':>7} {'fx gap':>7} {'game fx':>7} {'our fx':>7} {'JS':>5}  worst shot (ours)"]
    for r in rows:
        gap = r["ours"] - r["twinOurs"] if isinstance(r.get("ours"), float) and isinstance(r.get("twinOurs"), float) else None
        w = max(r["shots"], key=lambda s: s["ours"]) if r["shots"] else None
        ws = f"{w['shot']} t {w['t']:.2f} {w['pose']}: {w['ours']:.2f}" if w else ""
        lines.append(f"{r['name']:<34} {r['group']:<18} {f(r['ours'])} {f(r.get('twinOurs'))} {f(gap)} {f(r.get('gameFx'))} {f(r.get('ourFx'))} {'n/a':>5}  {ws}")
    open(os.path.join(a.out, "table.txt"), "w", encoding="utf8").write("\n".join(lines) + "\n")
    print("\n".join(lines))

    sheets =os.path.join(a.out, "sheets")
    os.makedirs(sheets, exist_ok=True)
    tw_, th_ = 480, 270
    for group in dict.fromkeys(r["group"] for r in rows):
        tiles = []
        for r in rows:
            if r["group"] != group or not r["shots"]:
                continue
            gp, gshots = game_shots(r["pair"])
            for s in r["shots"]:
                n = s["shot"]
                ours = os.path.join(a.out, r["name"], f"shot-{n}.png")
                if not os.path.exists(ours) or n - 1 >= len(gp):
                    continue
                g = Image.open(gp[n - 1]).convert("RGB")
                o = Image.open(ours).convert("RGB")
                dd = np.clip(np.abs(np.asarray(g, dtype=np.int16) - np.asarray(o, dtype=np.int16)) * 3, 0, 255).astype(np.uint8)
                label = f"{r['name']} shot {n} t {s['t']:.2f} pose {s['pose']}: ours vs game {s['ours']:.2f}"
                if "gameFx" in s:
                    label += f" (game fx {s['gameFx']:.2f}, our fx {s.get('ourFx', float('nan')):.2f})"
                tiles.append((label, [g.resize((tw_, th_), Image.LANCZOS), o.resize((tw_, th_), Image.LANCZOS),
                                      Image.fromarray(dd).resize((tw_, th_), Image.LANCZOS)]))
        if not tiles:
            continue
        lh = 16
        sheet = Image.new("RGB", (3 * tw_, len(tiles) * (th_ + lh)), (24, 24, 24))
        draw = ImageDraw.Draw(sheet)
        for i, (label, ims) in enumerate(tiles):
            y = i * (th_ + lh)
            draw.text((4, y + 2), label + "   [game | ours | |d| x3]", fill=(230, 230, 230))
            for j, im in enumerate(ims):
                sheet.paste(im, (j * tw_, y + lh))
        safe = re.sub(r"[^A-Za-z0-9_.-]+", "-", group)
        sheet.save(os.path.join(sheets, f"{safe}.jpg"), quality=88)
        print("sheet:", os.path.join(sheets, f"{safe}.jpg"), f"({len(tiles)} rows)")


if __name__ == "__main__":
    sys.exit(main())
