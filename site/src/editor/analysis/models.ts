import DATA from "../../../../shared/data.json" with { type: "json" };

export interface ModelFile {
  id: string;
  key: string;
  size: number;
  sha256: string;
  parts: { url: string; size: number }[];
}

interface Listed {
  size: number;
  sha256: string;
  parts: { file: string; size: number }[];
}

const LOCAL = /^(localhost|127\.0\.0\.1|\[::1\])$/.test(location.hostname);
// as the viewer's dataUrl: the dev server's /data/, else the data CDN
const CDN = "https://cdn.envs.beatleader.com/";

export function modelFile(id: string): ModelFile {
  const model = (DATA.models as Record<string, Listed>)[id];
  if (!model)
    throw new Error(
      `shared/data.json lists no model ${id}: run tools/data_manifest.py`,
    );
  const page =
    typeof document === "undefined" ? location.href : document.baseURI;
  const url = (name: string) =>
    LOCAL ? new URL(`data/${name}`, page).href : CDN + name;
  return {
    id,
    key: `${location.origin}/models/${model.sha256}`,
    size: model.size,
    sha256: model.sha256,
    parts: model.parts.map((part) => ({
      url: url(part.file),
      size: part.size,
    })),
  };
}
