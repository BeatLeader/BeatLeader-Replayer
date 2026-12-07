<script lang="ts">
	import type {HitScoreConfigs} from '../../app/hit-score-configs.svelte.ts';

	let {configs}: {configs: HitScoreConfigs} = $props();
</script>

<!-- in the panel's #hsvActive hint -->
{configs.active}
