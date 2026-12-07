import {mount} from 'svelte';
import type {IconPaths} from '#lib/icons.ts';
import type {ReeSabers} from '../../app/reesabers.svelte.ts';

const host = (tab: string) => document.querySelector<HTMLElement>(`.settings-tab-pane[data-tab="${tab}"] .subTabPane[data-sub="reesabers"]`);

// The Sabers and Notes tabs' ReeSabers sub-tabs (the settings panel's markup leaves them empty; its island hydrates around
// them): the first one shown loads the package, then each gets its pane (a chunk of its own, loaded with the package).
export function mountReeSabers(ree: ReeSabers, icons: IconPaths) {
	const hosts = [...document.querySelectorAll<HTMLElement>('.settings-tab-pane .subTabPane[data-sub="reesabers"]')];
	const shown = new MutationObserver(() => {
		if (hosts.every(h => h.hidden)) return;
		shown.disconnect();
		ree.load();
	});
	for (const h of hosts) shown.observe(h, {attributes: true, attributeFilter: ['hidden']});
	ree.loaded.then(() => import('./ReeSabersPane.svelte')).then(({default: ReeSabersPane}) => {
		for (const scope of ree.scopes) {
			const target = host(scope.tab);
			if (target) mount(ReeSabersPane, {target, props: {ree, scope, icons}});
		}
	});
}
