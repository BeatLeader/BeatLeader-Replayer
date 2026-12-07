<script lang="ts">
	import * as hsv from '../../../app/hsv-config.ts';
	import {MODES, SAMPLE_CUTS, sampleDetails} from '../../../app/hsv-edit.ts';
	import {drawText, type PreviewAssets} from './render2d.ts';
	import PreviewCanvas from './PreviewCanvas.svelte';
	import {BG, DPR, opaque, scoreOpts, type EditSession} from './session.svelte.ts';

	let {session}: {session: EditSession} = $props();

	const current = $derived(String(session.json.displayMode || 'None').toLowerCase());

	function draw(canvas: HTMLCanvasElement, a: PreviewAssets, name: string) {
		const r = hsv.loadConfig({...session.json, displayMode: name});
		if (!r.config) return;
		const j = hsv.judge(r.config, sampleDetails(SAMPLE_CUTS[2]));
		drawText(canvas, a, j.text, opaque(j.color), scoreOpts(session.italics), {maxScale: 200 * DPR, pad: 3 * DPR, background: BG});
	}

	function pick(name: string) {
		session.json.displayMode = name;
		session.commit();
	}
</script>

<div class="hsvSection">
	<h4>What a hit score shows</h4>
	<div class="hsvModes">
		{#each MODES as mode}
			<button class={['hsvMode', current === mode.name.toLowerCase() && 'selected']} disabled={session.ro} title={`HitScoreVisualizer: ${mode.name}`} onclick={() => pick(mode.name)}
				><PreviewCanvas width={112} height={44} class="hsvModeCanvas" draw={(canvas, a) => draw(canvas, a, mode.name)} /><span class="hsvModeName">{mode.label}</span><span
					class="hsvModeDesc">{mode.description}</span
				></button
			>
		{/each}
	</div>
</div>
