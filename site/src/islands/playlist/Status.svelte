<script lang="ts">
	import type {PlaylistPanel} from './playlist-panel.svelte.ts';

	let {panel}: {panel: PlaylistPanel} = $props();
</script>

{panel.status.text}{#if panel.status.link}{' '}<a href={panel.status.link.href} target="_blank">{panel.status.link.text}</a>{/if}
