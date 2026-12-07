<script lang="ts">
	import Icon from '#lib/Icon.svelte';
	import type {PlaylistPanel} from './playlist-panel.svelte.ts';

	let {panel}: {panel: PlaylistPanel} = $props();
</script>

{#if panel.voteBox}{@const box = panel.voteBox}<div class="playlistVoteHead">
		<Icon name="square-poll-vertical" /><b>{box.question}</b>
	</div><div class="playlistVoteMeta">
		<span id="playlistVoteTime" title={panel.voteTimeTitle}>{panel.voteTime}</span><span>{box.picks}</span><span>{box.voters}</span
		>{#if box.votesFinal}<span>Votes are final</span>{/if}
	</div>{#if box.controls.length}<div class="playlistVoteActions">
			{#each box.controls as control, i (i)}{#if control.kind === 'text'}<span>{control.text}</span>{:else if control.kind === 'submit'}<button
						class="playlistButton"
						disabled={!control.enabled}
						onclick={() => panel.submitPicks()}>{control.label}</button
					>{:else if control.kind === 'takeBack'}<button
						class="playlistVoteLink"
						disabled={!control.enabled}
						onclick={() => panel.submitBallot([])}>Take back my vote</button
					>{:else if panel.endConfirming}<span>End it now?</span><button class="playlistVoteLink danger" onclick={() => panel.endVote()}
						>End vote</button
					><button class="playlistVoteLink" onclick={() => panel.renderVote()}>Keep it</button>{:else}<button
						class="playlistVoteLink danger"
						title="End the vote now, its results stay"
						onclick={() => (panel.endConfirming = true)}>End vote</button
					>{/if}{/each}
		</div>{/if}{#if box.note}<div class="playlistVoteNote">{box.note}</div>{/if}{/if}
