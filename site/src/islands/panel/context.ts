import { getContext } from "svelte";
import type { SettingsPanel } from "./settings-panel.svelte.ts";

const PANEL = Symbol("settings panel");

// The island's components' panel: the context its render or hydration gets.
export function panelContext(panel: SettingsPanel): Map<symbol, SettingsPanel> {
  return new Map([[PANEL, panel]]);
}

export function usePanel(): SettingsPanel {
  return getContext<SettingsPanel>(PANEL);
}
