<script lang="ts">
	import * as hsv from '../../../app/hsv-config.ts';
	import {cellValue, colorAt, formatValue, listSpec, moveThreshold, regionAt, regions, splitRegion, type HsvItem, type Region, type View} from '../../../app/hsv-edit.ts';
	import {DPR, clamp01, css, type EditSession} from './session.svelte.ts';

	// The list's regions over the value range: the replay's values as a histogram above, a region's start dragged (or
	// moved with the arrow keys) and a region split with a double-click.
	let {
		session,
		key,
		list,
		values,
		V,
		selected,
		onselect,
		onchange,
	}: {
		session: EditSession;
		key: string;
		list: HsvItem[];
		values: number[] | null;
		V: View;
		selected: number;
		onselect: (index: number) => void;
		onchange: (next: HsvItem[]) => void;
	} = $props();

	const REGION_TINTS = ['#44527a', '#5a4a7a', '#3f6e5e', '#76643f', '#764252', '#3f6a76'];

	const L = $derived(listSpec(key));
	const ro = $derived(session.ro);
	const fmt = (v: number) => formatValue(key, v);
	const pct = (v: number) => clamp01((v - V.min) / V.step / V.cells) * 100;
	const count = (from: number, to: number) => (values ? values.filter(v => v >= from && v < to).length : null);
	// the first label that fits its width (% of a bar of about 420 px, about 6 px a character)
	const labelFor = (texts: string[], width: number) => texts.find(x => width > x.length * 1.5 + 2) ?? null;
	const colorOf = (v: number) => colorAt(list, v);

	let bar = $state<HTMLDivElement>();
	let hist = $state<HTMLCanvasElement>();
	let tip = $state<{text: string; left: number} | null>(null);
	// a boundary while it is dragged: its region and the list it would make
	let drag = $state<{index: number; next: HsvItem[]} | null>(null);

	const regs = $derived(regions(list, L.max));
	const low = $derived(regs.length ? regs[0].from : Infinity);
	const uncovered = $derived.by(() => {
		if (low <= V.min) return null;
		const n = count(-Infinity, low);
		return {width: pct(low), n};
	});
	const segments = $derived(
		regs.flatMap((r, k) => {
			if (r.to <= V.min) return [];
			const item = list[r.index];
			let background: string;
			if (L.colored) {
				const c = css(colorOf(r.from));
				background = item.fade && r.index > 0 ? `linear-gradient(90deg, ${c}, ${css(hsv.readColor(list[r.index - 1].color))})` : c;
			} else background = REGION_TINTS[k % REGION_TINTS.length];
			const left = pct(r.from);
			const width = pct(r.to) - left;
			const n = count(r.from, r.to);
			const from = r.from < V.min ? '◂' : fmt(r.from);
			const above = r.index > 0 ? Number(list[r.index - 1].threshold) : 0;
			const upTo = r.index > 0 ? ` to ${L.step >= 1 ? fmt(above - 1) : 'below ' + fmt(above)}` : '';
			return [
				{
					region: r,
					style: `left:${left}%;width:${width}%;background:${background}`,
					title: `${fmt(r.from)} and up${upTo}${n !== null ? `: ${n} cut${n === 1 ? '' : 's'}` : ''}`,
					label: labelFor(n !== null ? [`${from} · ${n}`, String(n)] : [from], width),
				},
			];
		}),
	);
	// the boundaries: each region's start in view
	const handles = $derived(regs.filter(r => r.from >= V.min && r.from <= V.max));
	// the range's ends and each boundary in view (one every 7 % at most)
	const ticks = $derived.by(() => {
		const out: {value: number; left: number; first: boolean}[] = [];
		let last = -Infinity;
		const all: [number, boolean][] = [[V.min, true], ...regs.filter(r => r.from > V.min && r.from <= V.max).map((r): [number, boolean] => [r.from, false])];
		for (const [value, first] of all) {
			const p = pct(value);
			if (p - last < 7 || p > 93) continue;
			out.push({value, left: p, first});
			last = p;
		}
		return out;
	});

	function handleAt(r: Region): number {
		return drag && drag.index === r.index ? Number(drag.next[r.index].threshold) : r.from;
	}

	// cellAt: the cell under the pointer; edgeAt: the nearest cell edge (a boundary's value)
	function fraction(e: {clientX: number}) {
		const r = bar!.getBoundingClientRect();
		return clamp01((e.clientX - r.left) / Math.max(1, r.width));
	}
	const cellAt = (e: {clientX: number}) => cellValue(V, Math.min(V.cells - 1, Math.floor(fraction(e) * V.cells)));
	const edgeAt = (e: {clientX: number}) => cellValue(V, Math.min(V.cells - 1, Math.round(fraction(e) * V.cells)));

	function hover(e: PointerEvent) {
		if (e.buttons) return;
		const v = cellAt(e);
		const i = regionAt(list, v);
		const n = values ? values.filter(x => (L.step >= 1 ? Math.round(x) === v : x >= v && x < v + L.step)).length : null;
		tip = {text: `${fmt(v)}${n !== null ? ` · ${n} cut${n === 1 ? '' : 's'}` : ''}${i < 0 ? ' · no region' : ''}`, left: pct(v + V.step / 2)};
	}

	function split(e: MouseEvent, r: Region) {
		e.stopPropagation();
		const v = cellAt(e);
		if (v > r.from && v < r.to) onchange(splitRegion(list, r.index, v));
	}

	// the arrow keys move a boundary a step (shift: five)
	function arrowKey(e: KeyboardEvent, r: Region) {
		const d = e.key === 'ArrowLeft' || e.key === 'ArrowDown' ? -1 : e.key === 'ArrowRight' || e.key === 'ArrowUp' ? 1 : 0;
		if (!d) return;
		e.preventDefault();
		const next = moveThreshold(list, r.index, r.from + d * L.step * (e.shiftKey ? 5 : 1), L.step);
		if (next[r.index].threshold === list[r.index].threshold) return;
		onchange(next);
	}

	function grab(e: PointerEvent, r: Region) {
		e.preventDefault();
		e.stopPropagation();
		(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
		drag = {index: r.index, next: list};
	}

	function pull(e: PointerEvent, r: Region) {
		if (!drag || drag.index !== r.index) return;
		const next = moveThreshold(list, r.index, edgeAt(e), L.step);
		drag = {index: r.index, next};
		const t = Number(next[r.index].threshold);
		tip = {text: fmt(t), left: pct(t)};
	}

	function drop(r: Region) {
		if (!drag || drag.index !== r.index) return;
		const next = drag.next;
		drag = null;
		tip = null;
		if (next !== list && next[r.index].threshold !== list[r.index].threshold) onchange(next);
	}

	function drawHistogram(canvas: HTMLCanvasElement) {
		const w = (canvas.width = Math.max(100, Math.round((canvas.clientWidth || 400) * DPR)));
		const h = canvas.height;
		const ctx = canvas.getContext('2d')!;
		ctx.clearRect(0, 0, w, h);
		if (!values || !values.length) return;
		const counts = new Array<number>(V.cells).fill(0);
		for (const v of values) {
			if (v < V.min) continue;
			counts[Math.min(V.cells - 1, Math.floor((v - V.min) / V.step + 1e-9))]++;
		}
		const top = Math.max(1, ...counts);
		const bw = w / V.cells;
		for (let k = 0; k < V.cells; k++) {
			if (!counts[k]) continue;
			const bh = Math.max(2 * DPR, Math.sqrt(counts[k] / top) * (h - 2));
			ctx.fillStyle = L.colored ? css(colorOf(cellValue(V, k))) : 'rgba(255,255,255,0.75)';
			ctx.fillRect(k * bw + (bw > 3 ? 0.5 : 0), h - bh, Math.max(1, bw - (bw > 3 ? 1 : 0)), bh);
		}
	}

	$effect(() => {
		if (hist) drawHistogram(hist);
	});
</script>

<div class="hsvBarWrap">
	<canvas class="hsvHist" width="400" height={String(30 * DPR)} bind:this={hist} onpointermove={hover} onpointerleave={() => (tip = null)}></canvas>
	<!-- svelte-ignore a11y_no_static_element_interactions -->
	<div class="hsvBar" bind:this={bar} onpointermove={hover} onpointerleave={() => (tip = null)}>
		{#if uncovered}
			{@const label = labelFor(uncovered.n !== null ? [`none · ${uncovered.n}`, String(uncovered.n)] : ['none'], uncovered.width)}
			<div
				class="hsvRegion uncovered"
				style={`left:0%;width:${uncovered.width}%`}
				title={L.colored ? 'No region: the score in white' : 'No region: the part shows nothing'}
			>
				{#if label}<span class="hsvRegionLabel">{label}</span>{/if}
			</div>
		{/if}
		{#each segments as s (s.region.index)}
			<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
			<div
				class={['hsvRegion', s.region.index === selected && 'selected']}
				data-index={String(s.region.index)}
				style={s.style}
				title={s.title}
				onclick={e => {
					e.stopPropagation();
					onselect(s.region.index);
				}}
				ondblclick={ro ? undefined : e => split(e, s.region)}
			>
				{#if s.label}<span class="hsvRegionLabel">{s.label}</span>{/if}
			</div>
		{/each}
		{#if !ro}
			{#each handles as r (r.index)}
				<div
					class="hsvHandle"
					style={`left:${pct(handleAt(r))}%`}
					title={`${fmt(r.from)}: drag to move (or the arrow keys)`}
					role="slider"
					tabindex="0"
					aria-label={`Region start ${fmt(r.from)}`}
					aria-valuemin={L.min}
					aria-valuemax={L.max}
					aria-valuenow={r.from}
					onkeydown={e => arrowKey(e, r)}
					onpointerdown={e => grab(e, r)}
					onpointermove={e => pull(e, r)}
					onpointerup={() => drop(r)}
					onpointercancel={() => drop(r)}
				></div>
			{/each}
		{/if}
	</div>
	<div class="hsvTip" hidden={!tip} style={tip ? `left:${tip.left}%` : undefined}>{tip?.text ?? ''}</div>
	<div class="hsvScale">
		{#each ticks as t}<span class={t.first ? 'first' : ''} style={`left:${t.left}%`}>{fmt(t.value)}</span>{/each}<span class="last" style="left:100%">{fmt(V.max)}</span>
	</div>
	{#if !ro}
		<p class="hint">Drag a white boundary to move it, double-click inside a region to split it there, click a region to edit it below.</p>
	{/if}
</div>
