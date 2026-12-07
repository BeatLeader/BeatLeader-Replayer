<script lang="ts">
	import Icon from '#lib/Icon.svelte';
	import {usePanel} from '../settings-panel.svelte.ts';

	const panel = usePanel();
	// src/app/colors.ts's, once the island is in
	const colors = $derived(panel.mounted ? (panel.views.colors ?? null) : null);
</script>

<button class="settingButton" id="resetColors" style:display={colors && !colors.view.resetShown ? 'none' : undefined} onclick={() => colors?.reset()}
	><Icon name="rotate-right" /> Reset colors</button
>
