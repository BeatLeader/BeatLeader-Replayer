// The page's modules whose states the panel's specials draw (their views, made reactive by src/app/views.svelte.ts) and
// whose methods they call, registered (./lazy.ts views) before the island is in.
import type {Camera} from '../../app/camera.ts';
import type {Cinema} from '../../app/cinema.ts';
import type {Colors} from '../../app/colors.ts';
import type {CustomLevels} from '../../app/customlevels.ts';
import type {Jump} from '../../app/gameplay.ts';
import type {NoteStyle} from '../../app/notes.ts';
import type {ViewerSettings} from '../../app/viewer.ts';

export interface PanelViews {
	camera?: Camera;
	cinema?: Cinema;
	colors?: Colors;
	customLevels?: CustomLevels;
	jump?: Jump;
	notes?: NoteStyle;
	// the Environment tab's parts
	viewer?: ViewerSettings;
	// the map view's "My maps…"
	openLocalMaps?: () => void;
	// "Open playlist": an id or link (an error text when it names none), a .bplist / .bsorlist file
	playlists?: {open(text: string): string | null; openFile(file: File): Promise<void>};
}
