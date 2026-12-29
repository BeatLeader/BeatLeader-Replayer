import {
  BeatModsList,
  CustomModelError,
  beatmods_asset,
  beatmods_asset_url,
  beatmods_download_error,
  beatmods_list_error,
  beatmods_list_url,
  beatmods_mismatch_error,
  custom_model_md5,
} from "../pkg/bsr_web.js";
import { net } from "../net/net.ts";
import { failure, modelBody } from "./packs.ts";

export interface BeatModsAsset {
  id: number;
  type: string;
  name: string;
  uploader: string;
  icon: string;
  video: boolean;
  md5: string;
  size: number;
  download: string;
  file: string;
  refusal: string | null;
  source: string;
  page: string;
}

export interface BeatModsCard extends BeatModsAsset {
  sub: string;
  title: string;
}

export interface BeatModsPage {
  cards: BeatModsCard[];
  total: number;
  page: number;
  pages: number;
  line: string;
  chips: string[];
}

const lists = new Map<string, Promise<BeatModsList>>();
const assets = new Map<number, Promise<BeatModsAsset>>();

const proxied = (url: string) => net(url) !== url;

function requestError(
  url: string,
  error: unknown,
  line: (status?: number, why?: string) => string,
): Error {
  if (error instanceof Response) return new Error(line(error.status));
  if (!proxied(url) && error instanceof TypeError) return new Error(line());
  return new Error(line(undefined, String((error as Error)?.message || error)));
}

async function get(url: string): Promise<Response> {
  const response = await fetch(net(url), {
    signal: AbortSignal.timeout(60000),
  });
  if (!response.ok) throw response;
  return response;
}

export function beatModsList(type: string): Promise<BeatModsList> {
  if (!lists.has(type)) {
    const url = beatmods_list_url(type);
    const list = get(url)
      .then((r) => r.text())
      .then((text) => new BeatModsList(text))
      .catch((error) => {
        lists.delete(type);
        if (typeof error === "string") throw new Error(error);
        throw requestError(url, error, beatmods_list_error);
      });
    lists.set(type, list);
  }
  return lists.get(type)!;
}

export function beatModsAsset(id: number): Promise<BeatModsAsset> {
  if (!assets.has(id)) {
    const url = beatmods_asset_url(id);
    const asset = get(url)
      .then((r) => r.text())
      .then((text) => JSON.parse(beatmods_asset(text)) as BeatModsAsset)
      .catch((error) => {
        assets.delete(id);
        if (typeof error === "string") throw new Error(error);
        throw requestError(url, error, beatmods_list_error);
      });
    assets.set(id, asset);
  }
  return assets.get(id)!;
}

export async function beatModsFile(
  kind: string,
  asset: BeatModsAsset,
): Promise<ArrayBuffer> {
  if (asset.refusal) throw new Error(asset.refusal);
  let bytes: ArrayBuffer | null;
  try {
    bytes = await modelBody(await get(asset.download));
  } catch (error) {
    throw requestError(asset.download, error, (status, why) =>
      beatmods_download_error(asset.name, status, why),
    );
  }
  if (!bytes) throw failure(kind, CustomModelError.TooBig);
  if (asset.md5 && custom_model_md5(new Uint8Array(bytes)) !== asset.md5)
    throw new Error(beatmods_mismatch_error(asset.name));
  return bytes;
}
