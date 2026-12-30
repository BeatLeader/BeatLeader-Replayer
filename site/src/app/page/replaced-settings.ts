// Page settings that what plays needs only while it plays.
import type { Values } from "../settings/settings.ts";
import { settings } from "./state.ts";

const has = (values: object, key: string) =>
  Object.prototype.hasOwnProperty.call(values, key);

// Returns what puts the replaced ones back.
export function replaceSettings(values: Values): () => void {
  const before = settings.page;
  const keys = Object.keys(values);
  const replaced = keys.map((key) =>
    has(before, key) ? before[key] : undefined,
  );
  settings.setPage(values);
  return () => {
    const page = settings.page;
    keys.forEach((key, i) => {
      if (replaced[i] === undefined) delete page[key];
      else page[key] = replaced[i];
    });
    settings.replacePage(page);
  };
}
