// apart from song-elements.ts: the settings import this headless (SSR)
const AAC_SONG = "song-aac";

export function isAacSong(src: string | null): boolean {
  return typeof src === "string" && src.endsWith("/" + AAC_SONG);
}
