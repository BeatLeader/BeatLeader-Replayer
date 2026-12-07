<script lang="ts">
	import {assetUrl} from '#lib/asset-url.ts';
	import Icon from '#lib/Icon.svelte';

	// a characteristic's icon (PreviewUi.icon), the cube for one without
	let {file}: {file: string | null} = $props();
</script>

{#if file}<span class="modeIcon" style="--icon: url('{assetUrl(file)}')" aria-hidden="true"></span>{:else}<Icon name="cube" />{/if}
