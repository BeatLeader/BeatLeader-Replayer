// The Notes tab: note scale and the miss / bad cut / 115 highlights, viewer-only looks (off in game comparisons). Each
// highlight effect (Outline, Decal, Tint) per category has a paint: off, a color, or a cyclic gradient (a hidden input
// holding the stops; the swatch opens the editor under the row). The player's note style is ./viewer.ts's; here the
// paints' inputs and the gradient editor (its rules: crates/bsr-shell-play's note_style in the engine package).
import {asIs, type Reactive} from './customlevels.ts';
import {gradient_css, gradient_label, gradient_preset, gradient_presets, gradient_stop_limits, gradient_stops} from './pkg/bsr_web.js';

// settings.ts's store as the paints write it
export interface NoteSettings {
	settings: Record<string, unknown>;
	get(key: string): unknown;
	sync(key?: string | null): void;
	onChange(listener: (settings: unknown, key: string | null) => void): void;
}

// the highlight key (hl<Effect><Category>) whose gradient is edited
export interface NotesView {
	editing: string | null;
}

export class NoteStyle {
	readonly view: NotesView;
	// [id, name, stops]
	readonly presets: [string, string, string][] = JSON.parse(gradient_presets());
	readonly minStops: number;
	readonly maxStops: number;
	readonly #settings: NoteSettings;

	constructor(settings: NoteSettings, reactive: Reactive = asIs) {
		this.#settings = settings;
		this.view = reactive({editing: null});
		[this.minStops, this.maxStops] = gradient_stop_limits();
		// the editor closes when its paint is no gradient any more
		settings.onChange(() => {
			if (this.view.editing && settings.get(this.view.editing) !== 'gradient') this.close();
		});
	}

	// '#rrggbb,...' -> its stops (too few: the rainbow's)
	stops(text: string): string[] {
		return JSON.parse(gradient_stops(text));
	}

	// the stops' preset id, else 'custom'
	presetOf(stops: string[]): string {
		return gradient_preset(JSON.stringify(stops));
	}

	// a gradient setting's preset name, else 'Custom'
	name(text: string): string {
		return gradient_label(text);
	}

	css(stops: string[]): string {
		return gradient_css(JSON.stringify(stops));
	}

	// a paint input's change (its id: the setting): not Settings.bind's kinds, saved on input
	input(key: string, value: string) {
		this.#settings.settings[key] = value;
		this.#settings.sync(key);
	}

	toggle(key: string) {
		this.view.editing = this.view.editing === key ? null : key;
	}

	close() {
		this.view.editing = null;
	}
}
