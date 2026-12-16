// The root's plainGlass class turns ui.css's backdrop blur off; applied when this module evaluates, before the bar shows.
import { phone } from "../settings/device.ts";
import { storedSetting } from "../settings/stored.ts";

export function applyGlass(setting: unknown): void {
  document.documentElement.classList.toggle("plainGlass", setting === false);
}

const stored = storedSetting("uiGlass");
applyGlass(stored === undefined ? !phone() : stored);
