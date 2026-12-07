<script lang="ts">
	import type {SettingsPanel} from './settings-panel.svelte.ts';

	let {panel}: {panel: SettingsPanel} = $props();

	const style = $derived.by(() => {
		const r = panel.frame;
		return r ? `left: ${r.left}px; top: ${r.top}px; width: ${r.width}px; height: ${r.height}px` : undefined;
	});
</script>

<!-- the side view a camera setting changes, outlined -->
<div id="peekFrame" class={{shown: !!panel.frame}} {style}></div>
