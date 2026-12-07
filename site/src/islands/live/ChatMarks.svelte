<script lang="ts">
	import type {ChatPanel} from './chat-panel.svelte.ts';

	// The timeline's mark per message of the recording that plays.
	let {panel}: {panel: ChatPanel} = $props();
</script>

<div class="lcMarks" aria-hidden="true">{#each panel.marks as left, k (k)}<span class="lcMark" style:left="{left}%"></span>{/each}</div>
