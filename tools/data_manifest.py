"""Content-hashed names for the viewer's game-derived data (environment packs, scene index, objects pack, game clips).

The engine and the data change together, so a page must never pair a new engine with a browser's cached older file:
every data file goes to the CDN as `<stem>.<sha256[:12]>.<ext>`, and shared/data.json (generated here, deployed with
the page and embedded in the app) lists the names that build was made with: objects, sfx (the game's cut sound clips),
packs, astcPacks (the packs' ASTC builds, `<stem>-astc.<hash>.bsenv.gz`, loaded by devices without BC compression),
scenes (environment scene -> pack), ext (extension modules) and models (the editor's analysis models: each one's
size, SHA-256 and its gzip's parts). The page fetches them from BeatLeader's data CDN
(net.js dataUrl), or from the dev server's /data/ route on localhost.

  python tools/data_manifest.py            write shared/data.json and copy every file the upload folder lacks into it
  python tools/data_manifest.py --check    exit 1 if shared/data.json does not match the data files

Inputs: web/envs/*.bsenv.gz, web/envs/scenes.json, web/envs-astc/*.bsenv.gz (the game-data repo's bsr-astcpack; each
must have been built from the current web/envs pack, which its <stem>.source.sha256 names),
web/objects.bsobj.gz, web/gameclips.bssfx.gz, web/ext/*.wasm, web/models/*/<name>.onnx.parts.json with their parts
(tools/model_parts.py; a part goes up as `<name>.<sha256[:12]>.onnx.part<N>`). Upload
the new files (default data-upload/) to the CDN's root BEFORE the deploy that carries the new shared/data.json.
tools/serve.py serves the same names under /data/ after checking each hash, so a stale shared/data.json 404s there too.
"""
import argparse
import hashlib
import json
import pathlib
import shutil
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
WEB = ROOT / "web"
OUT = ROOT / "shared" / "data.json"
HASH_CHARS = 12
ASTC_SUFFIX = "-astc"


def hashed_name(path, stem, ext):
    digest = hashlib.sha256(path.read_bytes()).hexdigest()[:HASH_CHARS]
    return f"{stem}.{digest}.{ext}"


def manifest():
    envs = WEB / "envs"
    packs = {}
    files = {}
    for p in sorted(envs.glob("*.bsenv.gz")):
        stem = p.name[: -len(".bsenv.gz")]
        name = hashed_name(p, stem, "bsenv.gz")
        packs[stem] = name
        files[name] = p
    astc_packs = {}
    for p in sorted((WEB / "envs-astc").glob("*.bsenv.gz")):
        stem = p.name[: -len(".bsenv.gz")]
        if stem not in packs:
            sys.exit(f"{p} is the ASTC build of a pack web/envs lacks")
        source = p.with_name(stem + ".source.sha256")
        built_from = source.read_text(encoding="ascii").strip() if source.exists() else None
        if built_from != hashlib.sha256((envs / f"{stem}.bsenv.gz").read_bytes()).hexdigest():
            sys.exit(f"{p} was not built from the current web/envs/{stem}.bsenv.gz: rerun the game-data bsr-astcpack")
        name = hashed_name(p, stem + ASTC_SUFFIX, "bsenv.gz")
        astc_packs[stem] = name
        files[name] = p
    scenes = json.loads((envs / "scenes.json").read_text(encoding="utf-8"))
    missing = sorted(f"{scene} -> {pack}" for scene, pack in scenes.items() if pack not in packs)
    if missing:
        sys.exit("scenes.json names packs web/envs lacks: " + ", ".join(missing))
    objects = WEB / "objects.bsobj.gz"
    objects_name = hashed_name(objects, "objects", "bsobj.gz")
    files[objects_name] = objects
    clips = WEB / "gameclips.bssfx.gz"
    if not clips.exists():
        sys.exit(f"{clips} is missing: the game-data tools' game_clips.py makes it from a Beat Saber install")
    clips_name = hashed_name(clips, "gameclips", "bssfx.gz")
    files[clips_name] = clips
    # extension modules built elsewhere (ReeSabers-Rust's tools/build.py copies its wasm here)
    ext = {}
    for p in sorted((WEB / "ext").glob("*.wasm")):
        ext[p.stem] = hashed_name(p, p.stem, "wasm")
        files[ext[p.stem]] = p
    models = {}
    for listing in sorted((WEB / "models").glob("*/*.onnx.parts.json")):
        stem = listing.name[: -len(".onnx.parts.json")]
        model = json.loads(listing.read_text(encoding="utf-8"))
        parts = []
        for i, part in enumerate(model["parts"]):
            name = hashed_name(listing.parent / part["file"], stem, f"onnx.part{i}")
            files[name] = listing.parent / part["file"]
            parts.append({"file": name, "size": part["size"]})
        models[stem] = {"size": model["size"], "sha256": model["sha256"], "parts": parts}
    if not models:
        sys.exit(f"{WEB / 'models'} has no models: tools/model_parts.py makes them")
    data = {"objects": objects_name, "sfx": clips_name, "packs": packs, "astcPacks": astc_packs,
            "scenes": dict(sorted(scenes.items())), "ext": ext, "models": models}
    return data, files


def render(data):
    return json.dumps(data, indent="\t", ensure_ascii=False) + "\n"


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--check", action="store_true", help="only compare shared/data.json with the data files")
    ap.add_argument("--upload-dir", default=str(ROOT / "data-upload"), help="where the hashed copies go")
    a = ap.parse_args()
    data, files = manifest()
    text = render(data)
    current = OUT.read_bytes().decode("utf-8") if OUT.exists() else None
    if a.check:
        if current == text:
            print(f"shared/data.json matches ({len(files)} files)")
            return 0
        print("shared/data.json is stale: run python tools/data_manifest.py")
        return 1
    if current != text:
        OUT.write_bytes(text.encode("utf-8"))
        print(f"wrote {OUT}")
    else:
        print(f"{OUT} unchanged")
    upload = pathlib.Path(a.upload_dir)
    upload.mkdir(parents=True, exist_ok=True)
    new = []
    for name, src in sorted(files.items()):
        dst = upload / name
        if not dst.exists():
            shutil.copyfile(src, dst)
            new.append(dst)
    if new:
        size = sum(p.stat().st_size for p in new) / 1048576
        print(f"{len(new)} new file(s) in {upload} ({size:.1f} MB): upload them to the CDN's root before deploying")
        for p in new:
            print(f"  {p.name}")
    else:
        print(f"nothing new to upload ({len(files)} files already in {upload})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
