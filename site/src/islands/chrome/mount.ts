import { flushSync, hydrate, mount } from "svelte";
import ChromeBar from "./ChromeBar.svelte";
import ChromeMenus from "./ChromeMenus.svelte";
import HotkeyHelp from "./notices/HotkeyHelp.svelte";
import HotkeyNotification from "./notices/HotkeyNotification.svelte";
import type { Ui } from "./ui/ui.svelte.ts";

// Hydrates the server's #chromeBar and #chromeMenus in place; the hotkeys' notification and help go at the body's end.
export function mountChrome(ui: Ui): void {
  hydrate(ChromeBar, {
    target: document.getElementById("chromeBar")!,
    props: { ui },
  });
  hydrate(ChromeMenus, {
    target: document.getElementById("chromeMenus")!,
    props: { ui },
  });
  mount(HotkeyNotification, {
    target: document.body,
    props: { notification: ui.notification, icons: ui.icons },
  });
  mount(HotkeyHelp, {
    target: document.body,
    props: { help: ui.help, icons: ui.icons },
  });
  flushSync();
  ui.mounted = true;
  flushSync();
}
