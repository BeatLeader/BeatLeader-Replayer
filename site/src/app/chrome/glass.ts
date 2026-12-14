// The root's plainGlass class turns ui.css's backdrop blur off; applied when this module evaluates, before the bar shows.
import { phone } from "../settings/device.ts";

export function applyGlass(setting: unknown): void {
  document.documentElement.classList.toggle("plainGlass", setting === false);
}

applyGlass(
  (() => {
    try {
      const stored = (JSON.parse(localStorage.getItem("settings")!) || {})
        .uiGlass;
      return stored === undefined ? !phone() : stored;
    } catch {
      return !phone();
    }
  })(),
);
