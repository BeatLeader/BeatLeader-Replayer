import { render } from "svelte/server";
import ChromeBar from "#islands/chrome/ChromeBar.svelte";
import ChromeMenus from "#islands/chrome/ChromeMenus.svelte";
import { serverChrome } from "#islands/chrome/server.ts";
import { panelContext } from "#islands/panel/context.ts";
import { SettingsPanel } from "#islands/panel/settings-panel.svelte.ts";
import SettingsPanelView from "#islands/panel/SettingsPanelView.svelte";
import { PlaylistPanel } from "#islands/playlist/panel/playlist-panel.svelte.ts";
import { PlaylistPicker } from "#islands/playlist/picker/playlist-picker.svelte.ts";
import PlaylistPanelView from "#islands/playlist/panel/PlaylistPanelView.svelte";
import PlaylistPickerView from "#islands/playlist/picker/PlaylistPickerView.svelte";
import { StartPage } from "#islands/start/start-page.svelte.ts";
import StartPageView from "#islands/start/StartPageView.svelte";
import icons from "../../../../shared/icons.json";

// The start page island's markup rendered as a root of its own: exactly the markers its hydrate() takes. (Rendered as a
// child of the page, a dev server's HMR compile follows it with an anchor comment the root does not expect.)
export function startPageHtml(): string {
  return render(StartPageView, { props: { page: new StartPage(), icons } })
    .body;
}

// The playlist islands' markup, likewise.
export function playlistPanelHtml(): string {
  return render(PlaylistPanelView, {
    props: { panel: new PlaylistPanel(), icons },
  }).body;
}

export function playlistPickerHtml(): string {
  return render(PlaylistPickerView, {
    props: { picker: new PlaylistPicker(), icons },
  }).body;
}

// The chrome's roots (#chromeBar, #chromeMenus), likewise.
export function chromeBarHtml(): string {
  return render(ChromeBar, { props: { ui: serverChrome(icons) } }).body;
}

export function chromeMenusHtml(): string {
  return render(ChromeMenus, { props: { ui: serverChrome(icons) } }).body;
}

// The settings panel island's (#settingsContainer .tab-container), a root of its own as the start page's.
export function settingsPanelHtml(): string {
  return render(SettingsPanelView, {
    props: { icons },
    context: panelContext(new SettingsPanel()),
  }).body;
}

// the page's data: its islands' markup (the page and /editor, src/routes)
export const pageIslands = () => ({
  startPage: startPageHtml(),
  playlistPanel: playlistPanelHtml(),
  playlistPicker: playlistPickerHtml(),
  settingsPanel: settingsPanelHtml(),
  chromeBar: chromeBarHtml(),
  chromeMenus: chromeMenusHtml(),
});
