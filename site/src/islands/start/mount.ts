import { flushSync, hydrate } from "svelte";
import StartPageView from "./StartPageView.svelte";
import {
  StartPage,
  type StartActions,
  type StartServices,
} from "./start-page.svelte.ts";

// Hydrates the server's #startPage content in place (the page and MapsFolder hold its elements).
export function mountStartPage(
  target: HTMLElement,
  actions: StartActions,
  services: StartServices,
): StartPage {
  const page = new StartPage({ actions, services });
  hydrate(StartPageView, { target, props: { page, icons: services.icons } });
  page.start(target);
  flushSync();
  return page;
}
