// src/app/settings.ts's store as the chrome uses it
export interface ChromeSettings {
	settings: Record<string, unknown>;
	get(key: string): unknown;
	set(key: string, value: unknown): void;
	num(key: string): number;
	sync(key?: string | null): void;
	onChange(listener: (settings: Record<string, unknown>, key: string | null) => void): void;
	shouldLoopReplays(): boolean;
	exportFile(): void;
	importText(text: string): void;
}

// The engine package's rules the chrome's states run (crates/bsr-shell-play, crates/bsr-shell-library): ui.svelte.ts
// passes them in; the server renders without them.
export type ChromeRules = Pick<typeof import('../../app/pkg/bsr_web.js'), 'format_seconds' | 'timeline_hover' | 'wheel_seek_time' | 'info_cards' | 'replay_map_hash' | 'map_outdated'>;

export type Notify = (text: string, icon: string, link?: NoteLink | null, note?: string) => void;

export interface NoteLink {
	text: string;
	href: string;
}
