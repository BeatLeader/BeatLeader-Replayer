<script lang="ts">
	import {MAX_TEXT, type Emote} from '../../app/live-shell.ts';
	import type {ChatPanel} from './chat-panel.svelte.ts';

	// The composer with its `!` / `@` dropdown and the emote picker above it; guests get the login line.
	let {panel}: {panel: ChatPanel} = $props();

	const c = $derived(panel.composer);
	const keep = (event: MouseEvent) => event.preventDefault();
</script>

<div class="lcComposer">
	<div class="lcDrop glass" role="listbox" hidden={!panel.dropView}>
		{#each panel.dropView?.items ?? [] as item, k (k)}
			{@const at = k === panel.dropView?.at}
			<button
				type="button"
				class={['lcDropItem', at && 'at', item.chatter && !item.chatter.online && 'away']}
				role="option"
				aria-selected={at}
				onmousedown={keep}
				onclick={() => panel.pickDrop(k)}
				>{#if item.command}<span class="lcCmd">{item.command.label}</span><span class="lcDropSub">{item.command.usage}</span><span class="lcDropDesc">{item.command.description}</span
					>{#if item.command.kind}<span class="lcDropKind">{item.command.kind}</span>{/if}{:else}<img class="lcDropAvatar" src={item.chatter.avatar} alt="" />{#if item.chatter.badge}<span
							class="lcRole {item.chatter.badge.class}">{item.chatter.badge.label}</span
						>{/if}<span class="lcDropName">{item.chatter.name}</span><span class="lcDropSub">{item.chatter.online ? 'here' : 'left'}</span>{/if}</button
			>
		{/each}
	</div>
	<div class="lcPicker glass" hidden={!panel.picker || !panel.pickerOpen} bind:this={panel.pickerEl}>
		{#if panel.picker && panel.pickerOpen}
			{@render group(panel.picker.channelTitle, panel.picker.channel)}
			{@render group('BeatLeader emotes', panel.picker.global)}
		{/if}
	</div>
	<div class="lcReplyTo" hidden={!c?.reply}>
		{#if c?.reply}<span>{c.reply}</span><button type="button" class="lcLink" title="Not a reply" onclick={() => panel.cancelReply()}>✕</button>{/if}
	</div>
	<div class="lcErr" hidden={!panel.errorLine}>{panel.errorLine ?? ''}</div>
	<div class="lcInputRow" hidden={!!c?.guest}>
		<button type="button" class="lcIcon lcEmoteBtn" title="Emotes" aria-label="Emotes" hidden={!panel.picker} bind:this={panel.emoteButton} onclick={event => panel.toggleEmotes(event)}>☺</button>
		<input
			class="lcInput"
			type="text"
			maxlength={MAX_TEXT}
			placeholder={c ? c.placeholder : 'Send a message'}
			aria-label="Chat message"
			disabled={!!c?.disabled}
			bind:value={panel.text}
			bind:this={panel.input}
			onkeydown={event => panel.keydown(event)}
			oninput={() => panel.updateDrop()}
			onclick={() => panel.updateDrop()}
			onblur={() => panel.blurred()}
		/>
		<button type="button" class="lcSend" disabled={!!c?.disabled} onclick={() => panel.send()}>Send</button>
	</div>
	<div class="lcCount">{panel.count}</div>
	<div class="lcLogin" hidden={!c?.guest}>
		{#if c?.guest}<a href="https://beatleader.com/signin" target="_blank" rel="noopener">Log in on BeatLeader</a> to chat and vote. Guests can watch and read the chat.{/if}
	</div>
</div>

{#snippet group(title: string, emotes: Emote[])}
	{#if emotes.length}
		<div class="lcSec">{title}</div>
		<div class="lcPickerGrid">
			{#each emotes as emote (emote.code)}
				<button type="button" class="lcPickerItem" title={emote.code} onmousedown={keep} onclick={() => panel.pickEmote(emote)}
					><img class="lcPickerImg" src={emote.url} alt={emote.code} title={emote.code} loading="lazy" decoding="async" draggable="false" /></button
				>
			{/each}
		</div>
	{/if}
{/snippet}
