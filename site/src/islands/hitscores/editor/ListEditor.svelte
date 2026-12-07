<script lang="ts">
	import {coverage, formatValue, listSpec, newRegion, token, viewOf, type HsvItem} from '../../../app/hsv-edit.ts';
	import RegionBar from './RegionBar.svelte';
	import RegionEditor from './RegionEditor.svelte';
	import type {EditSession} from './session.svelte.ts';

	// A judgment list's regions: the bar over the replay's cuts, the selected region's editor.
	let {session, key}: {session: EditSession; key: string} = $props();

	const L = $derived(listSpec(key));
	const view = $derived(session.view);
	// zoomed in until the viewer asks for the whole range
	const zoom = $derived(view.zoom[key] ?? true);

	const list = $derived(Array.isArray(session.json[key]) ? (session.json[key] as HsvItem[]) : null);
	const stats = $derived(session.stats);
	const values = $derived(stats.state === 'ready' ? stats.cuts.filter(c => L.cuts.includes(c.gameplay)).map(c => c[L.value]) : null);
	const V = $derived(list ? viewOf(key, list, values, zoom) : null);
	const selected = $derived.by(() => {
		const i = view.regions[key];
		if (!list) return -1;
		return i === undefined || i >= list.length ? (list.length ? 0 : -1) : i;
	});
	const note = $derived(list ? coverage(list, L.min, L.colored) : null);
	const what = $derived(L.gameplay === 'chainHead' ? 'chain head cuts' : 'cuts');
	const below = $derived(V && V.zoomed && values ? values.filter(v => v < V.min).length : 0);

	function change(next: HsvItem[]) {
		session.json[key] = next;
		session.commit();
	}

	function leaveOut() {
		delete session.json[key];
		session.commit();
	}
</script>

<div class="hsvSection">
	<div class="hsvSectionHead">
		<h4>{L.title}</h4>
		<span class="hsvFaint">{L.hint}</span>{#if V && V.zoomable}
			{@const zoomed = V.zoomed}
			<button
				class="hsvStyle hsvZoom"
				title={zoomed ? `Show the whole range ${formatValue(key, L.min)}-${formatValue(key, L.max)}` : 'Zoom in on the regions'}
				onclick={() => (view.zoom[key] = !zoomed)}>{zoomed ? 'Whole range' : 'Zoom in'}</button
			>
		{/if}
	</div>
	{#if !list || !V}
		<p class="hint">{L.colored ? 'No regions.' : `Left out: the “${token(L.token!)?.label}” part shows nothing.`}</p>
		{#if !session.ro}<button class="settingButton" onclick={() => change([newRegion(key)])}>Add regions</button>{/if}
	{:else}
		<RegionBar {session} {key} {list} {values} {V} {selected} onselect={i => (view.regions[key] = i)} onchange={change} />
		{#if note}<p class="hint">{note}</p>{/if}
		{#if stats.state === 'ready' && values}
			<p class="hint">
				{values.length
					? `Above the bar: this replay’s ${values.length} ${what}; each region shows how many fall in it${below ? ` (${below} below ${formatValue(key, V.min)}, off the zoomed bar)` : ''}.`
					: `This replay has no ${what} to show.`}
			</p>
		{:else if stats.state === 'pending'}
			<p class="hint">Counting this replay’s cuts...</p>
		{/if}
		{#if !session.ro && !list.length}<button class="settingButton" onclick={() => change([...list, newRegion(key)])}>Add a region</button>{/if}
		<div>
			{#if list[selected]}<RegionEditor {session} {key} index={selected} />{/if}
		</div>
		{#if !session.ro && !L.colored}<button class="settingButton hsvLeave" title="The part then shows nothing" onclick={leaveOut}>Leave this part out</button>{/if}
	{/if}
</div>
