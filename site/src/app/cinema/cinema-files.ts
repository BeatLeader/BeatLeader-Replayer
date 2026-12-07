// Cinema's files: the map's config, YouTube's stills and the proxy's reason for a video that does not play.
import type {
  CinemaPlayer,
  CinemaLoad,
  Capability,
  Still,
} from "./cinema-types.ts";
import { readMapFile } from "../library/custom-levels.ts";
import { zipEntry } from "../load/zip-entry.ts";
import { net } from "../net/net.ts";

export const CONFIG_NAMES = ["cinema-video.json", "theater-video.json"];

const CAPABILITY_ZIP_MAX = 64 << 20;

// BeatSaver's CDNs ignore ranges: the zip comes whole.
export async function findConfig(
  player: CinemaPlayer,
  loader: CinemaLoad["loader"],
  capability: Capability | null,
  signal: AbortSignal,
): Promise<{ name: string; bytes: Uint8Array; from: string } | null> {
  for (const name of CONFIG_NAMES) {
    const bytes = player.map_extra_file(name);
    if (bytes) return { name, bytes, from: "map" };
  }
  if (loader.localFiles) {
    for (const name of CONFIG_NAMES) {
      const bytes = await readMapFile(loader.localFiles, name).catch(
        () => null,
      );
      if (bytes) return { name, bytes, from: "folder" };
    }
  }
  if (loader.folderUrl) {
    if (!capability || !capability.any) return null;
    for (const name of CONFIG_NAMES) {
      try {
        const response = await fetch(net(loader.folderUrl + name), { signal });
        if (response.ok)
          return {
            name,
            bytes: new Uint8Array(await response.arrayBuffer()),
            from: "mirror",
          };
      } catch {
        if (signal.aborted) return null;
      }
    }
    for (const url of loader.coverZips || []) {
      try {
        const response = await fetch(net(url), { signal });
        if (!response.ok) continue;
        if (+(response.headers.get("content-length") ?? 0) > CAPABILITY_ZIP_MAX)
          return null;
        const buffer = await response.arrayBuffer();
        for (const name of CONFIG_NAMES) {
          const bytes = await zipEntry(buffer, name);
          if (bytes) return { name, bytes, from: "beatsaver zip" };
        }
        return null;
      } catch {
        if (signal.aborted) return null;
      }
    }
  }
  return null;
}

// oar2.jpg has the upload's own aspect, else maxresdefault / mqdefault (16:9); a missing one is a 120 x 90 placeholder.
export async function thumbnailImage(id: string): Promise<Still | null> {
  const base = `https://i.ytimg.com/vi/${encodeURIComponent(id)}/`;
  for (const name of ["oar2.jpg", "maxresdefault.jpg", "mqdefault.jpg"]) {
    try {
      const response = await fetch(base + name, { mode: "cors" });
      if (!response.ok) continue;
      const image = await createImageBitmap(await response.blob());
      if (!(image.width > 120 && image.height > 0)) {
        if (image.close) image.close();
        continue;
      }
      return {
        image,
        aspect: name === "oar2.jpg" ? image.width / image.height : 16 / 9,
      };
    } catch {}
  }
  return null;
}

export async function coverCrop(
  image: ImageBitmap,
  aspect: number,
): Promise<ImageBitmap> {
  const [w, h] = [image.width, image.height];
  const a = aspect > 0 ? aspect : w / h;
  const [sw, sh] = w / h > a ? [Math.round(h * a), h] : [w, Math.round(w / a)];
  if (sw === w && sh === h) return image;
  return createImageBitmap(
    image,
    Math.floor((w - sw) / 2),
    Math.floor((h - sh) / 2),
    sw,
    sh,
  );
}

// The proxy's error text for a 1-byte range GET ("ERROR: [youtube] <id>:" stripped).
export async function proxyReason(url: string): Promise<string | null> {
  try {
    const response = await fetch(url, { headers: { Range: "bytes=0-0" } });
    if (response.ok) return null;
    const text = (await response.text())
      .trim()
      .replace(/^ERROR:\s*(\[[^\]]*\]\s*)?([^:\s]+:\s*)?/i, "");
    return (text || `HTTP ${response.status}`).slice(0, 200);
  } catch {
    return null;
  }
}
