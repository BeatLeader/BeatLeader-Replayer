<script lang="ts">
	import * as hsv from '../../../app/hsv-config.ts';
	import {fromHex, newChainLink, sampleDetails, toHex, tokenSetFor} from '../../../app/hsv-edit.ts';
	import {drawText, type PreviewAssets} from './render2d.ts';
	import OpacityControl from './OpacityControl.svelte';
	import {BG, DPR, fourth, opaque, scoreOpts, type EditSession} from './session.svelte.ts';
	import TextBuilder from './TextBuilder.svelte';

	// Every link after a chain's head.
	let {session}: {session: EditSession} = $props();

	const link = $derived(session.json.chainLinkDisplay && typeof session.json.chainLinkDisplay === 'object' ? session.json.chainLinkDisplay : null);

	function preview(canvas: HTMLCanvasElement, text: string, a: PreviewAssets) {
		const c = hsv.loadConfig({...session.json, chainLinkDisplay: {...link, text}}).config;
		if (!c) return;
		const j = hsv.judge(c, sampleDetails({before: 0, center: 0, after: 0}, 'chainLink'));
		drawText(canvas, a, j.text, opaque(j.color), scoreOpts(session.italics), {maxScale: 300 * DPR, pad: 6 * DPR, background: BG});
	}
</script>

<div class="hsvSection">
	<div class="hsvSectionHead"><h4>Chain links</h4><span class="hsvFaint">Every link after a chain’s head (always 20 points)</span></div>
	{#if !link}
		<p class="hint">Not set: HitScoreVisualizer shows an underlined 20 in white.</p>
		{#if !session.ro}
			<button
				class="settingButton"
				onclick={() => {
					session.json.chainLinkDisplay = newChainLink();
					session.commit();
				}}>Set the link text</button
			>
		{/if}
	{:else}
		{@const item = link}
		<div class="hsvRow">
			<span class="hsvCell">Color</span><input
				type="color"
				value={toHex(hsv.readColor(item.color))}
				disabled={session.ro}
				aria-label="Color"
				oninput={e => {
					item.color = [...fromHex(e.currentTarget.value), fourth(item)];
					session.commit();
				}}
			/><OpacityControl {session} {item} />
		</div>
		<TextBuilder
			{session}
			selection="chainLink"
			text={item.text ?? ''}
			ctx={tokenSetFor(session.json)}
			onchange={text => {
				item.text = text;
				session.commit();
			}}
			caption="Its text"
			{preview}
		/>
		{#if !session.ro}
			<button
				class="settingButton hsvLeave"
				onclick={() => {
					delete session.json.chainLinkDisplay;
					session.commit();
				}}>Use HitScoreVisualizer’s</button
			>
		{/if}
	{/if}
</div>
