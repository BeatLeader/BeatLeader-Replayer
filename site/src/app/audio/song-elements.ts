// The songs' <audio> elements: a pool unlocked in a user gesture and the songs preloaded ahead.

const AAC_SONG = "song-aac";
const MAX_PRELOADED_SONGS = 3;
const SPARE_ELEMENTS = MAX_PRELOADED_SONGS + 2;

// iOS lets elements played once in a user gesture play later without one
const spareElements: HTMLAudioElement[] = [];
const unlockedElements = new WeakSet<HTMLAudioElement>();
const mediaNodes = new WeakMap<HTMLAudioElement, MediaElementAudioSourceNode>();
const preloadedSongs = new Map<string, HTMLAudioElement>();
let hadGesture = false;
let currentSongSrc: string | null = null;

export function isAacSong(src: string | null): boolean {
  return typeof src === "string" && src.endsWith("/" + AAC_SONG);
}

function unlockSpareElements(): void {
  while (spareElements.length < SPARE_ELEMENTS) {
    const audio = document.createElement("audio");
    audio.play().catch(() => {});
    audio.pause();
    unlockedElements.add(audio);
    spareElements.push(audio);
  }
}

export function createSongElement(src: string): HTMLAudioElement {
  const audio = spareElements.pop() || document.createElement("audio");
  audio.crossOrigin = "anonymous";
  audio.preload = "metadata";
  audio.setAttribute("src", src);
  return audio;
}

export function recycleSongElement(audio: HTMLAudioElement): void {
  audio.removeAttribute("src");
  audio.load();
  if (unlockedElements.has(audio) && spareElements.length < SPARE_ELEMENTS) {
    spareElements.push(audio);
  }
}

export function whenPlaying(audio: HTMLAudioElement): Promise<unknown> {
  if (!audio.paused && audio.readyState >= HTMLMediaElement.HAVE_FUTURE_DATA) {
    return Promise.resolve();
  }
  return new Promise((resolve) =>
    audio.addEventListener("playing", resolve, { once: true }),
  );
}

["click", "touchend", "keydown"].forEach((type) =>
  document.addEventListener(
    type,
    () => {
      hadGesture = true;
      unlockSpareElements();
    },
    true,
  ),
);

export function preloadSong(src: string): void {
  if (
    (hadGesture && !spareElements.length) ||
    preloadedSongs.has(src) ||
    src === currentSongSrc
  ) {
    return;
  }
  preloadedSongs.set(src, createSongElement(src));
  if (preloadedSongs.size > MAX_PRELOADED_SONGS) {
    const [oldest, audio] = preloadedSongs.entries().next().value!;
    preloadedSongs.delete(oldest);
    recycleSongElement(audio);
  }
}

export function takePreloadedSong(
  src: string,
): HTMLAudioElement | null | undefined {
  const audio = preloadedSongs.get(src);
  preloadedSongs.delete(src);
  if (
    audio &&
    hadGesture &&
    !unlockedElements.has(audio) &&
    spareElements.length
  ) {
    recycleSongElement(audio);
    return null;
  }
  return audio;
}

export function setCurrentSong(src: string | null): void {
  currentSongSrc = src;
}

export function mediaNodeOf(
  context: AudioContext,
  audio: HTMLAudioElement,
): MediaElementAudioSourceNode {
  const node = mediaNodes.get(audio) || context.createMediaElementSource(audio);
  mediaNodes.set(audio, node);
  return node;
}
