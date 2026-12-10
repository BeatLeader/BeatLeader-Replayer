"""Game-truth reference frames from the PC Beat Saber harness, game side only: one played capture per run, or a batch.

    python tools/pcref/capture.py --bsor R.bsor --map MAP.zip --name NAME --times 15,25 [--poses "0,1.7,0,0,0/..."]
        [--fov 60] [--size 1920x1080] [--tweaks "k=v;k=v"] [--set quality.mirror=off ...] [--player hideNoteSpawnEffect=true ...]
        [--chroma ChromaEventsDisabled=true ...] [--worker name] [--duration-pad seconds]
        [--map-file <file>=<name in the level folder> ...] [--fixed-random 0.25] [--probe-extra extra.json] [--no-probe]
        [--ree-config MainConfig.json] [--ree-prefs overrides.json]
    python tools/pcref/capture.py --batch plan.json [--only name,name]      (plan: a list of objects with the same keys)

Per run:
1. Waits until no other Beat Saber.exe runs (that is the user's game: never touched) and C: / D: have room, then takes
   the harness lock (take_lock) and the GPU lock (GpuLock).
2. Installs the map into CustomLevels/webparity-<hash> unless a level with the same Info.dat is there (left installed),
   copies --map-file files into it, and installs the WebParityProbe plugin with its config (NoRewind: a PLAYED capture,
   captureRewind=0 + FreezeStep ends the crossing frame at the shot).
3. settings-pc.ini with --set overrides and quest-PlayerData.dat with --player overrides (playerSpecificSettings keys)
   go to pcrun.ps1 -Desktop (FPFC, no headset), which swaps them into LocalLow and puts the user's back after; pcrun's
   and the game's PIDs go to --pids at launch. --chroma k=v changes the instance's UserData/Chroma.json for the run only:
   backed up into the pair folder first, restored (checked by SHA-256) before the harness lock is released. --ree-config
   does the same with the whole of UserData/ReeSabers/MainConfig.json (a ReeSabers harness's equipped presets), and
   --ree-prefs (a JSON object of keys) with UserData/ReeSabers.json (the player's PreferencesConfig: Vanilla*Mode ...).
4. After the run the probe DLL and config are MOVED into the pair folder, the locks released, and the pair folder
   CMP_ROOT/<name>-<run id> gets what bsr-shot reads: summary.json, gameclock.json, probe/ (freeze dumps), settings.ini,
   PlayerData.dat, capture.json. The map zip is copied to MAPS/<hash>.zip when absent.

Run with D:/bsq-perf/pcref/venv/Scripts/python.exe (or any Python 3). Pass Windows paths.
"""
import argparse
import datetime
import hashlib
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import threading
import time
import zipfile

PCREF = r"D:\bsq-perf\pcref"
# the harness root the game runs from (--root): set_root moves the instance paths below with it
ROOT = PCREF
INSTANCE = os.path.join(PCREF, "1.44.1")
CUSTOM_LEVELS = os.path.join(INSTANCE, "Beat Saber_Data", "CustomLevels")
PLUGINS = os.path.join(INSTANCE, "Plugins")
LOCK = os.path.join(PCREF, "harness.lock.d")
LOCK_QUEUE = os.path.join(PCREF, "harness.lock.queue")
PCRUN = r"C:\Users\vikto\Documents\GameNative\bsq-manager\tools\pcref\pcrun.ps1"
CMP_ROOT = r"D:\bsq-perf\pcref\webparity\cmp"
MAPS = r"D:\bsq-perf\pcref\webparity\maps"
PROBE_DLL = r"C:\Users\vikto\Documents\BSDlcConverter\tools\WebParityProbe\bin\Release\WebParityProbe.dll"
PROBE_CONFIG = os.path.join(INSTANCE, "UserData", "WebParityProbe.json")
PC_SETTINGS = r"D:\bsq-perf\pcref\webparity\settings-pc.ini"
PLAYER_DATA = os.path.join(PCREF, "quest-PlayerData.dat")
CHROMA_JSON = os.path.join(INSTANCE, "UserData", "Chroma.json")
REE_CONFIG = os.path.join(INSTANCE, "UserData", "ReeSabers", "MainConfig.json")
REE_PREFS = os.path.join(INSTANCE, "UserData", "ReeSabers.json")
OWNER = "BeatSaber-Rust-Replays Claude session, worker Pcref 1 (game references for new settings and mods)"
WORKER = "pcref1"
MIN_FREE = {"C:\\": 40e9, "D:\\": 15e9}


def set_root(root):
    """--root: another harness root (pcrun.ps1 -Root) with its own 1.44.1 instance, e.g. D:\\bsq-perf\\pcref-ree (the
    harness with ReeSabers). The harness lock, the GPU lock, the pair folders and the maps stay the shared ones."""
    global ROOT, INSTANCE, CUSTOM_LEVELS, PLUGINS, PROBE_CONFIG, CHROMA_JSON, REE_CONFIG, REE_PREFS
    ROOT = root
    INSTANCE = os.path.join(root, "1.44.1")
    CUSTOM_LEVELS = os.path.join(INSTANCE, "Beat Saber_Data", "CustomLevels")
    PLUGINS = os.path.join(INSTANCE, "Plugins")
    PROBE_CONFIG = os.path.join(INSTANCE, "UserData", "WebParityProbe.json")
    CHROMA_JSON = os.path.join(INSTANCE, "UserData", "Chroma.json")
    REE_CONFIG = os.path.join(INSTANCE, "UserData", "ReeSabers", "MainConfig.json")
    REE_PREFS = os.path.join(INSTANCE, "UserData", "ReeSabers.json")


def set_worker(name):
    """--worker: the name in the harness lock's owner file and the GPU lock line."""
    global OWNER, WORKER
    if name and name != WORKER:
        WORKER = name
        OWNER = f"BeatSaber-Rust-Replays Claude session, worker {name} (pcref game references, tools/pcref/capture.py)"


def log(*a):
    print(f"[{datetime.datetime.now().strftime('%H:%M:%S')}]", *a, flush=True)


def bsor_header(path):
    def rd(f):
        n = struct.unpack("<i", f.read(4))[0]
        return f.read(n).decode("utf-8", "replace")
    with open(path, "rb") as f:
        magic, _ver, _sec = struct.unpack("<iBB", f.read(6))
        if magic != 0x442D3D69:
            raise SystemExit(f"{path}: not a BSOR file")
        names = ["version", "gameVersion", "timestamp", "playerID", "playerName", "platform", "trackingSystem", "hmd",
                 "controller", "hash", "songName", "mapper", "difficulty"]
        info = {n: rd(f) for n in names}
        info["score"] = struct.unpack("<i", f.read(4))[0]
        info["mode"] = rd(f)
        info["environment"] = rd(f)
    return info


def beat_saber_processes():
    """[(pid, path)] of every running Beat Saber.exe."""
    cmd = ("Get-Process 'Beat Saber' -ErrorAction SilentlyContinue | ForEach-Object { \"$($_.Id)`t$($_.Path)\" }")
    out = subprocess.run(["powershell.exe", "-NoProfile", "-Command", cmd], capture_output=True, text=True).stdout
    procs = []
    for line in out.splitlines():
        if "\t" in line:
            pid, path = line.split("\t", 1)
            procs.append((int(pid), path.strip()))
    return procs


def wait_no_user_game(notes):
    announced = False
    while True:
        others = [(p, path) for p, path in beat_saber_processes()
                  if not path.lower().startswith(INSTANCE.lower())]
        if not others:
            return
        if not announced:
            msg = f"Beat Saber runs from {others} (the user's game): waiting, not starting"
            log(msg)
            notes.append(f"{datetime.datetime.now().isoformat(timespec='seconds')} {msg}")
            announced = True
        time.sleep(60)


def check_disk():
    for drive, need in MIN_FREE.items():
        free = shutil.disk_usage(drive).free
        if free < need:
            raise SystemExit(f"{drive} has {free / 1e9:.1f} GB free (< {need / 1e9:.0f} GB): not starting")


def take_lock(what, wait_seconds=3 * 3600):
    """compare.py's protocol: a ticket per waiter in LOCK_QUEUE (name = arrival time, mtime refreshed while waiting; a
    ticket not refreshed for 60 s is ignored), the oldest live ticket takes LOCK (mkdir) and writes its owner file."""
    deadline = time.time() + wait_seconds
    os.makedirs(LOCK_QUEUE, exist_ok=True)
    ticket = os.path.join(LOCK_QUEUE, f"{time.time_ns()}-{os.getpid()}")
    open(ticket, "w").close()
    announced = False
    try:
        while True:
            os.utime(ticket)
            live = sorted(t for t in os.listdir(LOCK_QUEUE)
                          if time.time() - os.path.getmtime(os.path.join(LOCK_QUEUE, t)) < 60)
            if live and live[0] == os.path.basename(ticket):
                try:
                    os.mkdir(LOCK)
                    break
                except FileExistsError:
                    pass
            owner_file = os.path.join(LOCK, "owner")
            owner = open(owner_file, encoding="utf-8", errors="replace").read() if os.path.exists(owner_file) else "?"
            if time.time() > deadline:
                raise SystemExit(f"harness lock held:\n{owner}")
            if not announced:
                log(f"harness lock held or queued ({len(live)} waiting), waiting:\n{owner}")
                announced = True
            time.sleep(5)
    finally:
        try:
            os.remove(ticket)
        except OSError:
            pass
    with open(os.path.join(LOCK, "owner"), "w", encoding="utf-8") as f:
        f.write(f"owner: {OWNER}\nwhat: {what}\nwhen: {datetime.datetime.now().isoformat(timespec='seconds')}\n"
                f"pid: {os.getpid()}\n")


def release_lock():
    """Our lock only: the owner file must be ours."""
    owner_file = os.path.join(LOCK, "owner")
    try:
        text = open(owner_file, encoding="utf-8", errors="replace").read()
    except OSError:
        log("harness lock: no owner file, left alone")
        return
    if OWNER not in text or f"pid: {os.getpid()}" not in text:
        log(f"harness lock is not ours, left alone:\n{text}")
        return
    os.remove(owner_file)
    os.rmdir(LOCK)
    log("harness lock released")


class GpuLock:
    """The machine's one-GPU-job lock file: wait for "free", write "busy <worker> <iso> game", re-read after 1 s; rewrite
    the timestamp every 2 min while held; "free" at the end. A "busy" older than 10 min is stale (taken over, noted).
    The " game" suffix tells the other workers a game run holds it (no builds meanwhile)."""

    def __init__(self, path, notes):
        self.path, self.notes, self.stop = path, notes, threading.Event()
        self.mine = None

    def _read(self):
        try:
            return open(self.path, encoding="utf-8").read().strip()
        except OSError:
            return "free"

    def _stamp(self):
        return f"busy {WORKER} {datetime.datetime.now().astimezone().isoformat(timespec='seconds')} game"

    def __enter__(self):
        announced = False
        while True:
            cur = self._read()
            stale = False
            m = re.match(r"busy \S+ (\S+)", cur)
            if m:
                try:
                    age = time.time() - datetime.datetime.fromisoformat(m.group(1)).timestamp()
                    stale = age > 600
                except ValueError:
                    pass
            if cur == "free" or stale:
                if stale:
                    self.notes.append(f"gpu lock: took over a stale '{cur}'")
                self.mine = self._stamp()
                open(self.path, "w", encoding="utf-8").write(self.mine)
                time.sleep(1)
                if self._read() == self.mine:
                    break
            elif not announced:
                log(f"gpu lock: '{cur}', waiting")
                announced = True
            time.sleep(5)
        log(f"gpu lock: {self.mine}")
        threading.Thread(target=self._beat, daemon=True).start()
        return self

    def _beat(self):
        while not self.stop.wait(120):
            if self._read() == self.mine:
                self.mine = self._stamp()
                open(self.path, "w", encoding="utf-8").write(self.mine)

    def __exit__(self, *exc):
        self.stop.set()
        if self._read() == self.mine:
            open(self.path, "w", encoding="utf-8").write("free")
            log("gpu lock: free")
        else:
            log(f"gpu lock: not ours any more ('{self._read()}'), left alone")


def info_bytes(folder):
    for f in os.listdir(folder):
        if f.lower() == "info.dat":
            with open(os.path.join(folder, f), "rb") as h:
                return h.read()
    return None


def install_map(zip_path, map_hash):
    """The level folder holding this zip's Info.dat: an installed one, else the zip's level unpacked into
    CustomLevels/webparity-<hash> (left installed afterwards)."""
    with zipfile.ZipFile(zip_path) as z:
        infos = sorted((n for n in z.namelist() if n.lower().rsplit("/", 1)[-1] == "info.dat"), key=len)
        if not infos:
            raise SystemExit("map zip has no Info.dat")
        prefix = infos[0][: len(infos[0]) - len("info.dat")]
        wanted = z.read(infos[0])
        for name in os.listdir(CUSTOM_LEVELS):
            folder = os.path.join(CUSTOM_LEVELS, name)
            if os.path.isdir(folder) and info_bytes(folder) == wanted:
                log(f"map already installed: {name}")
                return folder
        dst = os.path.join(CUSTOM_LEVELS, f"webparity-{map_hash}")
        root = os.path.realpath(dst)
        for n in z.namelist():
            if not n.startswith(prefix) or n.endswith("/"):
                continue
            out = os.path.realpath(os.path.join(dst, n[len(prefix):]))
            if not out.startswith(root + os.sep):
                raise SystemExit(f"map zip entry outside the level folder: {n}")
            os.makedirs(os.path.dirname(out), exist_ok=True)
            with z.open(n) as src, open(out, "wb") as f:
                shutil.copyfileobj(src, f)
        log(f"map installed: {dst} (left installed)")
        return dst


def ini_with(base, overrides):
    lines = open(base, encoding="utf-8-sig").read().splitlines()
    seen = set()
    for i, line in enumerate(lines):
        k, sep, _v = line.partition("=")
        if sep and k.strip() in overrides:
            lines[i] = f"{k.strip()}={overrides[k.strip()]}"
            seen.add(k.strip())
    missing = set(overrides) - seen
    if missing:
        raise SystemExit(f"settings keys not in {base}: {sorted(missing)}")
    return "\n".join(lines) + "\n"


def player_data_with(base, overrides):
    """quest-PlayerData.dat with playerSpecificSettings keys replaced in place (each key must occur exactly once)."""
    text = open(base, encoding="utf-8-sig").read()
    for k, v in overrides.items():
        pat = re.compile(r'("' + re.escape(k) + r'":)(true|false|-?[0-9.eE+-]+|"[^"]*")')
        hits = pat.findall(text)
        if len(hits) != 1:
            raise SystemExit(f"PlayerData key {k}: {len(hits)} occurrences (need exactly 1)")
        text = pat.sub(lambda m: m.group(1) + v, text)
    json.loads(text)  # still valid JSON
    return text


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def chroma_json_set(overrides, original, out_dir, record):
    """Writes `overrides` (key -> "true" / "false", each an existing bool key) into the instance's Chroma.json after
    backing up its `original` bytes into the pair folder. Call with the harness lock held; file_restore puts the
    original back. `record` gets the hashes."""
    backup = os.path.join(out_dir, "Chroma.json.orig")
    with open(backup, "wb") as f:
        f.write(original)
    if open(backup, "rb").read() != original:
        raise SystemExit(f"Chroma.json backup {backup} does not match the original")
    record.update({"file": CHROMA_JSON, "backup": backup, "original": sha256(original), "overrides": dict(overrides)})
    config = json.loads(original.decode("utf-8-sig"))
    for k, v in overrides.items():
        if k not in config or not isinstance(config[k], bool):
            raise SystemExit(f"Chroma.json key {k}: not a bool setting in {CHROMA_JSON}")
        if v not in ("true", "false"):
            raise SystemExit(f"Chroma.json {k}={v}: true or false")
        config[k] = v == "true"
    changed = (json.dumps(config, indent=2) + "\n").encode("utf-8")
    with open(CHROMA_JSON, "wb") as f:
        f.write(changed)
    record["changed"] = sha256(open(CHROMA_JSON, "rb").read())
    log(f"Chroma.json for this run: {overrides} (original {record['original'][:16]}…, backup {backup})")


def ree_config_set(source, original, out_dir, record):
    """The ReeSabers MainConfig for the run: `source`'s bytes in place of the instance's, whose `original` bytes are
    backed up into the pair folder first. Call with the harness lock held; file_restore puts the original back."""
    backup = os.path.join(out_dir, "MainConfig.json.orig")
    with open(backup, "wb") as f:
        f.write(original)
    if open(backup, "rb").read() != original:
        raise SystemExit(f"MainConfig.json backup {backup} does not match the original")
    data = open(source, "rb").read()
    json.loads(data.decode("utf-8-sig"))
    record.update({"file": REE_CONFIG, "backup": backup, "original": sha256(original), "source": source})
    with open(REE_CONFIG, "wb") as f:
        f.write(data)
    record["changed"] = sha256(open(REE_CONFIG, "rb").read())
    log(f"MainConfig.json for this run: {source} (original {record['original'][:16]}…, backup {backup})")


def ree_prefs_set(source, original, out_dir, record):
    """`source`'s JSON object (key -> value, each a key the instance's ReeSabers.json has) into that file after backing
    up its `original` bytes into the pair folder. Call with the harness lock held; file_restore puts the original
    back."""
    backup = os.path.join(out_dir, "ReeSabers.json.orig")
    with open(backup, "wb") as f:
        f.write(original)
    if open(backup, "rb").read() != original:
        raise SystemExit(f"ReeSabers.json backup {backup} does not match the original")
    overrides = json.load(open(source, encoding="utf-8-sig"))
    record.update({"file": REE_PREFS, "backup": backup, "original": sha256(original), "source": source,
                   "overrides": overrides})
    config = json.loads(original.decode("utf-8-sig"))
    for k, v in overrides.items():
        if k not in config:
            raise SystemExit(f"ReeSabers.json key {k}: not in {REE_PREFS}")
        config[k] = v
    with open(REE_PREFS, "wb") as f:
        f.write((json.dumps(config, indent=2) + "\n").encode("utf-8"))
    record["changed"] = sha256(open(REE_PREFS, "rb").read())
    log(f"ReeSabers.json for this run: {overrides} (original {record['original'][:16]}…, backup {backup})")


def file_restore(path, original, record, notes):
    """A config's original bytes back once no game runs from the instance (it may write its config at exit); the
    restore checked by hash."""
    name = os.path.basename(path)
    for _ in range(60):
        if not [pid for pid, exe in beat_saber_processes() if exe.lower().startswith(INSTANCE.lower())]:
            break
        time.sleep(5)
    else:
        notes.append(f"{name}: the instance's game still ran after 5 min; restoring anyway")
    record.setdefault("original", sha256(original))
    record.setdefault("backup", None)
    record["afterRun"] = sha256(open(path, "rb").read())
    with open(path, "wb") as f:
        f.write(original)
    record["restored"] = sha256(open(path, "rb").read())
    record["restoreOk"] = record["restored"] == record["original"]
    record["restoredAt"] = datetime.datetime.now().isoformat(timespec="seconds")
    log(f"{name} restored: {record['restored'][:16]}… ({'equals' if record['restoreOk'] else 'DIFFERS FROM'} the original)")
    if not record["restoreOk"]:
        notes.append(f"{name} restore hash {record['restored']} != original {record['original']} (backup {record['backup']})")


def probe_config(args, out_dir):
    if args.no_probe:
        return None
    config = {
        "FixedRandom": float(args.fixed_random), "Hide": [], "Dump": True,
        "Types": ["RandomAnimationStartTime", "ParticleSystem"], "Materials": [], "Trees": [], "GlobalTextures": [],
        "ScriptableObjects": [], "ReplayCameraDepthTexture": True,
        "CaptureTimes": [float(t) for t in args.times.split(",")],
        "NoRewind": True, "Clocks": True, "FrameDetail": True,
        "Out": os.path.join(out_dir, "probe"),
    }
    if args.probe_extra:
        for k, v in json.load(open(args.probe_extra, encoding="utf-8")).items():
            config[k] = config[k] + v if isinstance(v, list) and isinstance(config.get(k), list) else v
    if not config["NoRewind"]:
        raise SystemExit("played captures only (NoRewind)")
    return config


def write_gameclock(run_dir, probe_dir, out_dir):
    """The probe's fixedsteps.json, else the run's frames from frames.csv."""
    import csv
    schedule = os.path.join(probe_dir, "fixedsteps.json")
    clock = json.load(open(schedule, encoding="utf-8")) if os.path.exists(schedule) else {"cuts": []}
    if not clock.get("frames"):
        csvs = sorted(f for f in os.listdir(run_dir) if f.endswith(".frames.csv"))
        if csvs:
            with open(os.path.join(run_dir, csvs[0]), encoding="utf-8") as f:
                clock["frames"] = sorted({float(r["song_time"]) for r in csv.DictReader(f) if r.get("song_time")})
    if clock.get("frames") or clock.get("cuts"):
        with open(os.path.join(out_dir, "gameclock.json"), "w", encoding="utf-8") as f:
            json.dump(clock, f)
        return True
    return False


def run_one(args, notes):
    header = bsor_header(args.bsor)
    log(f"== {args.name}: {header['songName']} {header['difficulty']} {header['mode']} by {header['playerName']} "
        f"(hash {header['hash']}), times {args.times}, set {args.set}, player {args.player}")
    settings = dict(kv.split("=", 1) for kv in args.set)
    player = dict(kv.split("=", 1) for kv in args.player)
    chroma = dict(kv.split("=", 1) for kv in (args.chroma or []))
    check_disk()
    wait_no_user_game(notes)
    ree_config = getattr(args, "ree_config", None)
    ree_prefs = getattr(args, "ree_prefs", None)
    take_lock(f"pcrun.ps1 -Desktop wp-{args.name} (FPFC, no headset)"
              + (f"; UserData/Chroma.json changed for the run ({chroma}), restored before the release" if chroma else "")
              + (f"; UserData/ReeSabers/MainConfig.json = {ree_config} for the run, restored before the release" if ree_config else "")
              + (f"; UserData/ReeSabers.json changed by {ree_prefs} for the run, restored before the release" if ree_prefs else ""))
    installed_probe = False
    out_dir = None
    chroma_original = None
    chroma_record = {}
    ree_original = None
    ree_record = {}
    prefs_original = None
    prefs_record = {}
    try:
        with GpuLock(args.gpu_lock, notes):
            others = [(p, path) for p, path in beat_saber_processes() if not path.lower().startswith(INSTANCE.lower())]
            if others:
                notes.append(f"{args.name}: Beat Saber from {others} appeared before the launch: run skipped")
                raise SystemExit(f"the user's Beat Saber runs ({others}): not starting")
            level = install_map(args.map, header["hash"]) if args.map else None
            for spec in args.map_file:
                src, _, name = spec.partition("=")
                if not level:
                    raise SystemExit("--map-file needs --map")
                dst = os.path.join(level, name)
                if os.path.exists(dst) and os.path.getsize(dst) == os.path.getsize(src):
                    log(f"map file present: {dst}")
                else:
                    # a root that hard-links the shared instance's levels: a write in place would reach that instance
                    if os.path.exists(dst) and os.stat(dst).st_nlink > 1:
                        os.remove(dst)
                    shutil.copy2(src, dst)
                    log(f"map file copied: {dst} (left in place)")
            stamp = datetime.datetime.now().strftime("%Y%m%d-%H%M%S")
            out_dir = os.path.join(CMP_ROOT, f"{args.name}-{stamp}")
            os.makedirs(out_dir)
            ini = os.path.join(out_dir, "settings.ini")
            open(ini, "w", encoding="utf-8").write(ini_with(args.settings, settings))
            pdata = os.path.join(out_dir, "PlayerData.dat")
            open(pdata, "w", encoding="utf-8").write(player_data_with(args.player_data, player))
            if chroma:
                # read first: whatever happens from here, the finally block writes these bytes back
                chroma_original = open(CHROMA_JSON, "rb").read()
                chroma_json_set(chroma, chroma_original, out_dir, chroma_record)
            if ree_config:
                ree_original = open(REE_CONFIG, "rb").read()
                ree_config_set(ree_config, ree_original, out_dir, ree_record)
            if ree_prefs:
                prefs_original = open(REE_PREFS, "rb").read()
                ree_prefs_set(ree_prefs, prefs_original, out_dir, prefs_record)
            config = probe_config(args, out_dir)
            if config is not None:
                if os.path.exists(os.path.join(PLUGINS, "WebParityProbe.dll")):
                    raise SystemExit("a WebParityProbe.dll is already in the instance's Plugins (another run's?)")
                shutil.copy2(PROBE_DLL, os.path.join(PLUGINS, "WebParityProbe.dll"))
                with open(PROBE_CONFIG, "w", encoding="utf-8") as f:
                    json.dump(config, f, indent=2)
                installed_probe = True
            times = [float(t) for t in args.times.split(",")]
            tweaks = (f"capture={args.times};capturePose={args.poses};captureUi=0;captureFov={args.fov};"
                      f"captureSize={args.size};captureParticles=1;captureRewind=0")
            if args.tweaks:
                tweaks += ";" + args.tweaks
            n_freezes = len(times) * len([p for p in args.poses.split("/") if p.strip()])
            # pcrun's duration counts from the launch: a slow load can push a late capture time past it
            pad = float(args.duration_pad or 0)
            cmd = ["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", PCRUN, "-Root", ROOT, "-Replay", args.bsor,
                   "-Label", f"wp-{args.name}", "-Tweaks", tweaks, "-Duration", str(int(max(times) + 12 + 4 * n_freezes + pad)),
                   "-TimeoutSeconds", str(int(max(times) + 420 + pad)), "-Desktop", "-Settings", ini, "-PlayerData", pdata]
            json.dump({"args": vars(args), "cmd": cmd, "header": header}, open(os.path.join(out_dir, "capture.json"), "w",
                                                                             encoding="utf-8"), indent=1, default=str)
            log("game:", " ".join(cmd[6:]))
            t0 = time.time()
            proc = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf-8",
                                    errors="replace")
            with open(args.pids, "a", encoding="utf-8") as f:
                f.write(f"{datetime.datetime.now().isoformat(timespec='seconds')} pcrun powershell {proc.pid} {args.name}\n")
            game_pids = set()

            def watch():
                # the game's PID once pcrun has started it (pcrun stops it by its own rule)
                while proc.poll() is None and not game_pids:
                    for pid, path in beat_saber_processes():
                        if path.lower().startswith(INSTANCE.lower()) and pid not in game_pids:
                            game_pids.add(pid)
                            with open(args.pids, "a", encoding="utf-8") as f:
                                f.write(f"{datetime.datetime.now().isoformat(timespec='seconds')} game {pid} {path} {args.name}\n")
                    time.sleep(10)
            threading.Thread(target=watch, daemon=True).start()
            out, _ = proc.communicate()
            log(out.strip())
            log(f"pcrun exit {proc.returncode} after {time.time() - t0:.0f} s")
            if proc.returncode != 0:
                raise SystemExit(f"pcrun failed ({proc.returncode})")
            run_dir = None
            for line in out.splitlines():
                if line.startswith("saved to "):
                    run_dir = line[len("saved to "):].strip()
            if not run_dir:
                raise SystemExit("pcrun didn't report a run folder")
    finally:
        if installed_probe:
            # moved, not deleted: the instance back as it was before the run
            for src, name in ((os.path.join(PLUGINS, "WebParityProbe.dll"), "WebParityProbe.dll"),
                              (PROBE_CONFIG, "WebParityProbe.json")):
                try:
                    os.replace(src, os.path.join(out_dir, name))
                except OSError as e:
                    log(f"couldn't move {src}: {e}")
        if chroma_original is not None:
            # restored while the harness lock is still ours
            try:
                file_restore(CHROMA_JSON, chroma_original, chroma_record, notes)
            finally:
                if out_dir:
                    json.dump(chroma_record, open(os.path.join(out_dir, "chroma-json.json"), "w", encoding="utf-8"), indent=1)
        if ree_original is not None:
            try:
                file_restore(REE_CONFIG, ree_original, ree_record, notes)
            finally:
                if out_dir:
                    json.dump(ree_record, open(os.path.join(out_dir, "ree-config.json"), "w", encoding="utf-8"), indent=1)
        if prefs_original is not None:
            try:
                file_restore(REE_PREFS, prefs_original, prefs_record, notes)
            finally:
                if out_dir:
                    json.dump(prefs_record, open(os.path.join(out_dir, "ree-prefs.json"), "w", encoding="utf-8"), indent=1)
        release_lock()
    run_id = os.path.basename(run_dir)[:15]
    if abs(_secs(run_id) - _secs(stamp)) > 5:
        notes.append(f"{args.name}: run id {run_id} vs pair stamp {stamp}: > 5 s apart, bsr-shot won't find the probe dumps")
    captures = [f for f in os.listdir(run_dir) if f.endswith(".captures.json")]
    if not captures:
        raise SystemExit(f"{run_dir}: no captures.json")
    shots = json.load(open(os.path.join(run_dir, captures[0]), encoding="utf-8"))
    shots = shots.get("shots") or shots.get("Shots")
    write_gameclock(run_dir, os.path.join(out_dir, "probe"), out_dir)
    summary = {"replay": header, "gameRun": run_dir, "captureMode": "no-rewind", "settings": settings, "player": player,
               "mapFiles": args.map_file, "shots": [{"shot": i + 1, "songTime": s.get("songTime"), "pose": s.get("pose"),
                                                    "file": s.get("file")} for i, s in enumerate(shots)]}
    if chroma:
        summary["chroma"] = chroma
        summary["chromaJson"] = chroma_record
    if ree_config:
        summary["reeConfig"] = ree_record
    if ree_prefs:
        summary["reePrefs"] = prefs_record
    json.dump(summary, open(os.path.join(out_dir, "summary.json"), "w", encoding="utf-8"), indent=1)
    if args.map:
        zdst = os.path.join(MAPS, f"{header['hash'].upper()}.zip")
        if not os.path.exists(zdst):
            shutil.copy2(args.map, zdst)
            log(f"map zip copied for bsr-shot: {zdst}")
    log(f"pair: {out_dir} ({len(shots)} shots), game run {run_dir}")
    return out_dir


def _secs(stamp):
    return datetime.datetime.strptime(stamp, "%Y%m%d-%H%M%S").timestamp()


def parser():
    ap = argparse.ArgumentParser()
    ap.add_argument("--bsor")
    ap.add_argument("--map")
    ap.add_argument("--name")
    ap.add_argument("--times")
    ap.add_argument("--poses", default="0,1.7,0,0,0/0,1.7,0,30,10")
    ap.add_argument("--fov", default="60")
    ap.add_argument("--size", default="1920x1080")
    ap.add_argument("--tweaks", default="")
    ap.add_argument("--settings", default=PC_SETTINGS)
    ap.add_argument("--set", action="append", default=[], help="settings.ini override k=v")
    ap.add_argument("--player-data", default=PLAYER_DATA)
    ap.add_argument("--player", action="append", default=[], help="PlayerData playerSpecificSettings override k=v (JSON value)")
    ap.add_argument("--chroma", action="append", default=[], help="UserData/Chroma.json override k=true|false (this run only)")
    ap.add_argument("--worker", default="pcref1", help="the name in the harness lock owner and the GPU lock line")
    ap.add_argument("--root", default=PCREF, help="the harness root the game runs from (pcrun.ps1 -Root)")
    ap.add_argument("--duration-pad", default="0", help="seconds added to pcrun's -Duration (and timeout)")
    ap.add_argument("--map-file", action="append", default=[], help="<file>=<name>: copied into the level folder")
    ap.add_argument("--fixed-random", default="0.25")
    ap.add_argument("--probe-extra")
    ap.add_argument("--no-probe", action="store_true")
    ap.add_argument("--ree-config", help="a ReeSabers MainConfig.json for the run (restored after it)")
    ap.add_argument("--ree-prefs", help="a JSON object of UserData/ReeSabers.json keys for the run (restored after it)")
    ap.add_argument("--batch", help="JSON list of runs (objects with these keys, list values for set / player / map-file)")
    ap.add_argument("--only", help="with --batch: only these names (comma-separated)")
    ap.add_argument("--pids", required=True, help="file the PIDs are appended to at launch")
    ap.add_argument("--gpu-lock", required=True, help="the machine's GPU lock file")
    ap.add_argument("--stop", help="with --batch: a file whose existence ends the batch between runs")
    ap.add_argument("--pause", default="0", help="with --batch: seconds to wait after each run (other GPU lock users' turn)")
    return ap


def main():
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    ap = parser()
    args = ap.parse_args()
    set_worker(args.worker)
    set_root(args.root)
    with open(args.pids, "a", encoding="utf-8") as f:
        f.write(f"{datetime.datetime.now().isoformat(timespec='seconds')} capture.py {os.getpid()} "
                f"{args.batch or args.name} {args.only or ''}\n")
    notes = []
    results = []
    if args.batch:
        plan = json.load(open(args.batch, encoding="utf-8"))
        only = set(args.only.split(",")) if args.only else None
        for item in plan:
            if only and item["name"] not in only:
                continue
            if args.stop and os.path.exists(args.stop):
                log(f"stop file {args.stop}: ending before {item['name']}")
                break
            a = ap.parse_args(["--pids", args.pids, "--gpu-lock", args.gpu_lock])
            for k, v in item.items():
                setattr(a, k.replace("-", "_"), v)
            try:
                results.append((item["name"], run_one(a, notes)))
            except SystemExit as e:
                log(f"FAILED {item['name']}: {e}")
                results.append((item["name"], f"FAILED: {e}"))
            if args.pause:
                time.sleep(float(args.pause))
    else:
        for need in ("bsor", "name", "times"):
            if not getattr(args, need):
                ap.error(f"--{need} is required")
        results.append((args.name, run_one(args, notes)))
    log("results:")
    for name, r in results:
        log(f"  {name}: {r}")
    for n in notes:
        log(f"NOTE {n}")


if __name__ == "__main__":
    sys.exit(main())
