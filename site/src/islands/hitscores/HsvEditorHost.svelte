<script lang="ts">
	import type {IconPaths} from '#lib/icons.ts';
	import type {HitScoreConfigs} from '../../app/hit-score-configs.svelte.ts';

	// `host`: the panel's #hsvEditor, this component's target
	let {configs, icons, host}: {configs: HitScoreConfigs; icons: IconPaths; host: HTMLElement} = $props();

	// the editor and its model load when the editor first shows (the Hit scores tab opened)
	let shown = $state(false);
	$effect(() => {
		const seen = new ResizeObserver(entries => {
			if (!entries.some(entry => entry.contentRect.width > 0)) return;
			seen.disconnect();
			shown = true;
		});
		seen.observe(host);
		return () => seen.disconnect();
	});
	const loadEditor = () => import('./editor/HsvEditor.svelte');
</script>

{#if shown}
	{#await loadEditor() then { default: HsvEditor }}
		<HsvEditor {configs} {icons} {host} />
	{/await}
{/if}
