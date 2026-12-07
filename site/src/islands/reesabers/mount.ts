import { mount } from "svelte";
import type { IconPaths } from "#lib/icons.ts";
import type { ReeSabers } from "../../app/reesabers/reesabers.svelte.ts";

const host = (tab: string) =>
  document.querySelector<HTMLElement>(
    `.settings-tab-pane[data-tab="${tab}"] .subTabPane[data-sub="reesabers"]`,
  );

// The Sabers and Notes tabs' ReeSabers sub-tabs (empty in the panel's markup): the first one shown loads the package.
export function mountReeSabers(ree: ReeSabers, icons: IconPaths) {
  const hosts = [
    ...document.querySelectorAll<HTMLElement>(
      '.settings-tab-pane .subTabPane[data-sub="reesabers"]',
    ),
  ];
  const shown = new MutationObserver(() => {
    if (hosts.every((host) => host.hidden)) return;
    shown.disconnect();
    ree.load();
  });
  for (const host of hosts)
    shown.observe(host, { attributes: true, attributeFilter: ["hidden"] });
  ree.loaded
    .then(() => import("./ReeSabersPane.svelte"))
    .then(({ default: ReeSabersPane }) => {
      for (const scope of ree.scopes) {
        const target = host(scope.tab);
        if (target)
          mount(ReeSabersPane, { target, props: { ree, scope, icons } });
      }
    });
}
