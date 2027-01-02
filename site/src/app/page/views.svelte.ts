// The page modules' view states made reactive for the islands; the modules stay plain TypeScript (Node tests).
import { mount } from "svelte";
import ICON_PATHS from "../../../../shared/icons.json" with { type: "json" };
import ClipLayer from "../../islands/clip/ClipLayer.svelte";
import type { ClipTool } from "../../islands/clip/clip.svelte.ts";
import InspectLayer from "../../islands/inspect/InspectLayer.svelte";
import type { InspectTool } from "../../islands/inspect/inspect.svelte.ts";
import MapSettingsBannerView from "../../islands/panel/MapSettingsBanner.svelte";
import CinemaLayer from "../../islands/stage/CinemaLayer.svelte";
import SideViewButtons from "../../islands/stage/SideViewButtons.svelte";
import type { Cinema } from "../cinema/cinema.ts";
import type { MapSettings } from "../settings/map-settings.ts";
import type { ViewerSettings } from "../settings/viewer.ts";

export function reactive<T extends object>(value: T): T {
  const state = $state(value);
  return state;
}

export function mountMapSettingsBanner(settings: MapSettings) {
  const host = document.getElementById("settingsContainer");
  if (host)
    mount(MapSettingsBannerView, {
      target: host,
      anchor: host.querySelector(".tab-container") ?? undefined,
      props: { settings, icons: ICON_PATHS },
    });
}

export function mountCinemaLayer(stage: HTMLElement, cinema: Cinema) {
  mount(CinemaLayer, { target: stage, props: { cinema } });
}

export function mountClipLayer(stage: HTMLElement, clip: ClipTool) {
  mount(ClipLayer, { target: stage, props: { clip, icons: ICON_PATHS } });
}

export function mountInspectLayer(stage: HTMLElement, tool: InspectTool) {
  mount(InspectLayer, { target: stage, props: { tool, icons: ICON_PATHS } });
}

export function mountSideViews(stage: HTMLElement, viewer: ViewerSettings) {
  mount(SideViewButtons, {
    target: stage,
    anchor: document.getElementById("hudLayer")?.nextSibling ?? undefined,
    props: { viewer },
  });
}
