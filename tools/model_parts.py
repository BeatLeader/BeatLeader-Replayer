"""The editor's ONNX models as the page serves them: gzipped and cut into parts, Cloudflare taking 25 MiB a file.

  python tools/model_parts.py [source]     source (default models/): demucs/, adtof/, beatthis/ with the .onnx files

Each <dir>/<name>.onnx becomes web/models/<dir>/<name>.onnx.part0, .part1, ... (its gzip, 24 MiB a part) and
web/models/<dir>/<name>.onnx.parts.json: {"size", "sha256" (of the .onnx), "parts": [{"file", "size"}]}.
tools/data_manifest.py lists them in shared/data.json and copies them to the upload folder under content-hashed
names; the page joins and gunzips them (site/src/editor/analysis/fetch-model.ts). The folders' other files (LICENSE,
NOTICE.txt, README.md) are copied as they are.
"""
import argparse
import gzip
import hashlib
import json
import pathlib
import shutil

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "web" / "models"
PART = 24 << 20


def split(model, out_dir):
    raw = model.read_bytes()
    packed = gzip.compress(raw, compresslevel=9, mtime=0)
    parts = []
    for i, at in enumerate(range(0, len(packed), PART)):
        name = f"{model.name}.part{i}"
        chunk = packed[at : at + PART]
        (out_dir / name).write_bytes(chunk)
        parts.append({"file": name, "size": len(chunk)})
    manifest = {"size": len(raw), "sha256": hashlib.sha256(raw).hexdigest(), "parts": parts}
    (out_dir / f"{model.name}.parts.json").write_text(json.dumps(manifest, indent=1) + "\n", encoding="utf-8")
    return len(raw), len(packed), len(parts)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("source", nargs="?", default=str(ROOT / "models"))
    source = pathlib.Path(parser.parse_args().source)
    for path in sorted(p for p in source.rglob("*") if p.is_file()):
        out_dir = OUT / path.parent.relative_to(source)
        out_dir.mkdir(parents=True, exist_ok=True)
        if path.suffix != ".onnx":
            shutil.copyfile(path, out_dir / path.name)
            continue
        size, packed, count = split(path, out_dir)
        print(f"{path.relative_to(source).as_posix()}: {size:,} -> {packed:,} gzipped, {count} part{'s' if count > 1 else ''}")


if __name__ == "__main__":
    main()
