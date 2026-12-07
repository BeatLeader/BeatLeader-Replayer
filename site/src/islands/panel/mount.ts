import { flushSync, hydrate, mount } from "svelte";
import PeekFrame from "./PeekFrame.svelte";
import SettingsPanelView from "./SettingsPanelView.svelte";
import { panelContext } from "./context.ts";
import type { PanelServices } from "./panel-types.ts";
import { SettingsPanel } from "./settings-panel.svelte.ts";

// Hydrates the server's #settingsContainer .tab-container in place (the page's scripts hold its elements).
export function mountSettingsPanel(
  target: HTMLElement,
  services: PanelServices,
): SettingsPanel {
  const panel = new SettingsPanel(services);
  hydrate(SettingsPanelView, {
    target,
    props: { icons: services.icons },
    context: panelContext(panel),
  });
  panel.start(target);
  flushSync();
  mount(PeekFrame, {
    target: document.body,
    props: { peek: panel.cameraPeek },
  });
  return panel;
}
