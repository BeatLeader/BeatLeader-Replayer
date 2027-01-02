import type {
  Kind,
  KindInfo,
} from "../../islands/panel/custom-model-views.svelte.ts";
import {
  custom_model_kind,
  custom_player_saber_keys,
  custom_profile_keys,
} from "../pkg/bsr_web.js";

export const PROFILES = "customProfiles";
export const PROFILE = "customProfile";
const KINDS: Kind[] = ["saber", "note", "wall"];

let tables:
  | {
      profileKeys: string[];
      playerSaberKeys: string[];
      watchedKeys: Set<string>;
      info: Record<Kind, KindInfo>;
    }
  | undefined;

export function wasmTables() {
  if (!tables) {
    const profileKeys = custom_profile_keys();
    const playerSaberKeys = custom_player_saber_keys();
    tables = {
      profileKeys,
      playerSaberKeys,
      watchedKeys: new Set([
        ...profileKeys,
        ...playerSaberKeys,
        PROFILES,
        PROFILE,
      ]),
      info: Object.fromEntries(
        KINDS.map((kind) => [
          kind,
          JSON.parse(custom_model_kind(kind)) as KindInfo,
        ]),
      ) as Record<Kind, KindInfo>,
    };
  }
  return tables;
}
