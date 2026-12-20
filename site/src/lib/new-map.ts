export interface VideoSongView {
  readonly id: string;
  readonly thumbnail: string;
  readonly title: string | null;
  readonly channel: string | null;
  // the proxy's first lookup of a video takes 8–15 s
  readonly stage: "waiting" | "downloading" | "done" | "failed";
  readonly loaded: number;
  readonly total: number;
  readonly error: string | null;
  cancel(): void;
}

export interface NewMapRequest {
  song: File | VideoSongView;
  // null: detected
  bpm: number | null;
  cinema: boolean;
  analyze: boolean;
}

export const isVideoSong = (
  song: NewMapRequest["song"],
): song is VideoSongView => "thumbnail" in song;
