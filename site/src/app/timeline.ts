// The timeline's graph on the bottom bar's top edge, drawn on its canvases: the accuracy graph (or the map view's
// spectrogram) raised above the track on hover, its played part, the markers at rest on the track's edge and on the
// raised graph, the cursor and the next note's point. The graph's data, its grid and the markers' texts are
// crates/bsr-shell-play's timeline (the engine package's TimelineGraphData).
import type {TimelineGraphData} from './pkg/bsr_web.js';

// a marker of TimelineGraphData.markers()
export interface PlacedMarker {
	type: string;
	// the setting that shows it
	setting: string;
	time: number;
	accuracy: number;
	frac: number;
	text: string;
}

// CSS px: the curve between TOP and GRAPH_H - BOTTOM
export const GRAPH_H = 84;
const TOP = 18;
const BOTTOM = 8;
const MARKER_REST = 10;
const MARKER_TYPES = ['pause', 'fail', 'start', 'maxStreak', 'miss', 'badCut', 'wall', 'bomb'];

export interface TimelineCanvases {
	base: HTMLCanvasElement;
	played: HTMLCanvasElement;
	overlay: HTMLCanvasElement;
	markers: HTMLCanvasElement;
}

export class TimelineGraph {
	width = 0;
	dpr = 0;
	notes: [number, number][] = [];
	markers: PlacedMarker[] = [];
	range: [number, number] = [0, 100];
	// the map view's spectrogram in place of the accuracy graph
	spectrum: CanvasImageSource | null = null;
	// the cursor's x on the raised graph, null without one
	hoverX: number | null = null;
	#data: TimelineGraphData | null = null;
	readonly #canvases: TimelineCanvases;
	readonly #duration: () => number;
	readonly #shown: (m: PlacedMarker) => boolean;

	constructor(canvases: TimelineCanvases, duration: () => number, shown: (m: PlacedMarker) => boolean) {
		this.#canvases = canvases;
		this.#duration = duration;
		this.#shown = shown;
		loadMarkerImages().then(() => this.drawMarkers());
	}

	// false: nothing changed
	resize(width: number, dpr: number): boolean {
		if (!width || (width === this.width && dpr === this.dpr)) return false;
		this.width = width;
		this.dpr = dpr;
		return true;
	}

	reset(): void {
		this.spectrum = null;
		this.#data = null;
		this.notes = [];
		this.markers = [];
		for (const c of Object.values(this.#canvases)) c.getContext('2d')!.clearRect(0, 0, c.width, c.height);
	}

	setData(data: TimelineGraphData): void {
		this.#data = data;
		const flat = data.notes();
		this.notes = [];
		for (let i = 0; i + 1 < flat.length; i += 2) this.notes.push([flat[i], flat[i + 1]]);
		const [lo, hi] = data.range();
		this.range = [lo, hi];
		this.markers = JSON.parse(data.markers(this.#duration()));
	}

	y(acc: number): number {
		const [lo, hi] = this.range;
		return TOP + (1 - (acc - lo) / (hi - lo || 1)) * (GRAPH_H - TOP - BOTTOM);
	}

	x(t: number): number {
		const d = this.#duration();
		return d > 0 ? (t / d) * this.width : 0;
	}

	#prepare(canvas: HTMLCanvasElement, h: number): CanvasRenderingContext2D {
		const dpr = this.dpr || 1;
		canvas.width = Math.max(1, Math.round(this.width * dpr));
		canvas.height = Math.round(h * dpr);
		canvas.style.width = this.width + 'px';
		canvas.style.height = h + 'px';
		const ctx = canvas.getContext('2d')!;
		ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
		ctx.clearRect(0, 0, this.width, h);
		return ctx;
	}

	// The unplayed and the played graph; the played one shows through the clip at the playhead.
	drawGraphs(): void {
		if (!this.width) return;
		const base = this.#prepare(this.#canvases.base, GRAPH_H);
		const played = this.#prepare(this.#canvases.played, GRAPH_H);
		if (this.spectrum) {
			// dimmed past the playhead
			const y0 = 6;
			const h = GRAPH_H - BOTTOM + 2 - y0;
			for (const [ctx, alpha] of [
				[base, 0.5],
				[played, 1],
			] as const) {
				ctx.imageSmoothingEnabled = true;
				ctx.globalAlpha = alpha;
				ctx.drawImage(this.spectrum, 0, y0, this.width, h);
				ctx.globalAlpha = 1;
			}
			this.drawOverlay();
			return;
		}
		if (!this.notes.length || !this.#data) return;
		base.font = '600 10px system-ui, -apple-system, Segoe UI, sans-serif';
		base.textBaseline = 'bottom';
		const values = this.#data.grid_values();
		const labels = this.#data.grid_labels();
		for (const [i, v] of values.entries()) {
			const y = Math.round(this.y(v)) + 0.5;
			base.strokeStyle = 'rgba(255, 255, 255, 0.08)';
			base.lineWidth = 1;
			base.beginPath();
			base.moveTo(0, y);
			base.lineTo(this.width, y);
			base.stroke();
			base.fillStyle = 'rgba(0, 0, 0, 0.55)';
			base.fillText(labels[i], 5, y - 1);
			base.fillStyle = 'rgba(255, 255, 255, 0.55)';
			base.fillText(labels[i], 4, y - 2);
		}
		// the first note's accuracy held from the start, the last one's to the end
		const line = new Path2D();
		line.moveTo(0, this.y(this.notes[0][1]));
		for (const [t, a] of this.notes) line.lineTo(this.x(t), this.y(a));
		line.lineTo(this.width, this.y(this.notes[this.notes.length - 1][1]));
		const area = new Path2D(line);
		area.lineTo(this.width, GRAPH_H - BOTTOM + 2);
		area.lineTo(0, GRAPH_H - BOTTOM + 2);
		area.closePath();
		const draw = (ctx: CanvasRenderingContext2D, fill: string, stroke: string) => {
			ctx.fillStyle = fill;
			ctx.fill(area);
			ctx.lineJoin = 'round';
			ctx.lineCap = 'round';
			ctx.lineWidth = 1.5;
			ctx.strokeStyle = stroke;
			ctx.stroke(line);
		};
		draw(base, 'rgba(255, 255, 255, 0.09)', 'rgba(255, 255, 255, 0.75)');
		draw(played, 'rgba(232, 49, 125, 0.24)', '#f0478e');
		this.drawOverlay();
	}

	// The markers at rest on the track's top edge.
	drawMarkers(): void {
		if (!this.width) return;
		const ctx = this.#prepare(this.#canvases.markers, 14);
		for (const m of this.markers) {
			if (!this.#shown(m)) continue;
			const img = MARKER_IMAGES.normal[m.type];
			if (!ready(img)) continue;
			ctx.drawImage(img, m.frac * this.width - MARKER_REST / 2, 7 - MARKER_REST / 2, MARKER_REST, MARKER_REST);
		}
		this.drawOverlay();
	}

	// CSS px in the graph's box; y null: any height
	markersNear(x: number, y: number | null, rx: number, ry: number): PlacedMarker[] {
		return this.markers.filter(m => this.#shown(m) && Math.abs(m.frac * this.width - x) < rx && (y === null || Math.abs(this.y(m.accuracy * 100) - y) < ry));
	}

	// The cursor, the next note's point and the markers on the raised graph.
	drawOverlay(): void {
		if (!this.width) return;
		const x = this.hoverX;
		const ctx = this.#prepare(this.#canvases.overlay, GRAPH_H);
		const near = x === null ? [] : this.markersNear(x, null, 4, 0);
		for (const m of this.markers) {
			if (!this.#shown(m)) continue;
			const hovered = near.includes(m);
			const img = (hovered ? MARKER_IMAGES.hover : MARKER_IMAGES.normal)[m.type];
			if (!ready(img)) continue;
			const size = hovered ? 16 : 11;
			ctx.drawImage(img, m.frac * this.width - size / 2, this.y(m.accuracy * 100) - size / 2, size, size);
		}
		if (x === null) return;
		ctx.strokeStyle = 'rgba(255, 255, 255, 0.55)';
		ctx.lineWidth = 1;
		ctx.beginPath();
		ctx.moveTo(Math.round(x) + 0.5, 4);
		ctx.lineTo(Math.round(x) + 0.5, GRAPH_H);
		ctx.stroke();
		const note = this.nextNote(x);
		if (note) {
			ctx.fillStyle = '#fff';
			ctx.beginPath();
			ctx.arc(this.x(note[0]), this.y(note[1]), 3.5, 0, Math.PI * 2);
			ctx.fill();
			ctx.strokeStyle = 'rgba(232, 49, 125, 0.9)';
			ctx.lineWidth = 2;
			ctx.stroke();
		}
	}

	// the next note after the time at x: [time, accuracy %]
	nextNote(x: number): [number, number] | null {
		const d = this.#duration();
		if (!this.notes.length || !(d > 0) || !this.#data) return null;
		const i = this.#data.next_note((x / this.width) * d);
		return i === undefined ? null : this.notes[i];
	}
}

const ready = (img: HTMLImageElement | undefined): img is HTMLImageElement => !!img && img.complete && !!img.naturalWidth;

const MARKER_IMAGES: {normal: Record<string, HTMLImageElement>; hover: Record<string, HTMLImageElement>} = {normal: {}, hover: {}};
let markerLoad: Promise<unknown> | null = null;
function loadMarkerImages() {
	if (!markerLoad) {
		const loads: Promise<unknown>[] = [];
		for (const type of MARKER_TYPES) {
			for (const [set, suffix] of [
				['normal', ''],
				['hover', '-hover'],
			] as const) {
				const img = new Image();
				loads.push(new Promise(r => ((img.onload = r), (img.onerror = r))));
				img.src = `assets/img/${type}-timeline${suffix}.png`;
				MARKER_IMAGES[set][type] = img;
			}
		}
		markerLoad = Promise.all(loads);
	}
	return markerLoad;
}
