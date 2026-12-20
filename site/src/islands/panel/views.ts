// The page's modules whose states the specials draw and whose methods they call, registered before the island is in.
import type { Camera } from "../../app/settings/camera.ts";
import type { Cinema } from "../../app/cinema/cinema.ts";
import type { Colors } from "../../app/settings/colors.ts";
import type { CustomLevels } from "../../app/library/custom-levels.ts";
import type { Jump } from "../../app/settings/note-jump.ts";
import type { NoteStyle } from "../../app/settings/notes.ts";
import type { RenderQueue } from "../../app/render/queue.ts";
import type { SongView } from "../../app/settings/song-view.ts";
import type { ViewerSettings } from "../../app/settings/viewer.ts";

export interface PanelViews {
  camera?: Camera;
  cinema?: Cinema;
  colors?: Colors;
  customLevels?: CustomLevels;
  jump?: Jump;
  notes?: NoteStyle;
  // the Environment tab's parts
  viewer?: ViewerSettings;
  songView?: SongView | null;
  // the Rendering tab's, where the browser encodes video
  render?: RenderQueue;
  // the map view's "My maps…"
  openLocalMaps?: () => void;
  // "Open playlist": an id or link (an error text when it names none), a .bplist / .bsorlist file
  playlists?: {
    open(text: string): string | null;
    openFile(file: File): Promise<void>;
  };
}
