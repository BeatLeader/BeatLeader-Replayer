import * as boot from "../boot-pkg.ts";
import type {
  TrailRows,
  TrailRules,
  TrailTypeRow,
} from "../../islands/panel/panel-types.ts";

const KEYS = boot.trail_keys();

function values(get: (key: string) => unknown): string {
  return JSON.stringify(
    Object.fromEntries(KEYS.map((key) => [key, get(key) ?? null])),
  );
}

export const trailRules: TrailRules = {
  rows: (get) => JSON.parse(boot.trail_rows(values(get))) as TrailRows,
  typeRow: (get) =>
    JSON.parse(boot.trail_type_row(values(get))) as TrailTypeRow,
  pick: (get, value) =>
    JSON.parse(boot.trail_type_pick(values(get), value)) as [string, unknown][],
};
