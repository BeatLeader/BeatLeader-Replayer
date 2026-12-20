const ascii = (bytes: Uint8Array) => String.fromCharCode(...bytes);

// The first Ogg page holds the Vorbis identification header alone: "\x01vorbis" after the page's segment table.
export function isOggVorbis(bytes: Uint8Array): boolean {
  if (bytes.length < 28 || ascii(bytes.subarray(0, 4)) !== "OggS") return false;
  const at = 27 + bytes[26];
  return (
    bytes.length >= at + 7 &&
    bytes[at] === 1 &&
    ascii(bytes.subarray(at + 1, at + 7)) === "vorbis"
  );
}

const VIDEO_NOTE =
  /\s*[([][^)\]]*\b(?:official|video|audio|lyrics?|visuali[sz]er|mv|m\/v|hd|hq|4k)\b[^)\]]*[)\]]/gi;

// YouTube Music's art tracks: "<Artist> - Topic" channels with the plain title
export function songNames(
  title: string,
  channel: string | null,
): { songName: string; songAuthorName: string } {
  const clean = title.replace(VIDEO_NOTE, "").replace(/\s+/g, " ").trim();
  const topic = channel?.match(/^(.+) - Topic$/)?.[1];
  if (topic) return { songName: clean, songAuthorName: topic.trim() };
  const parts = clean.match(/^(.+?)\s+[-–—]\s+(.+)$/);
  if (parts)
    return { songName: parts[2].trim(), songAuthorName: parts[1].trim() };
  return {
    songName: clean,
    songAuthorName: (channel ?? "").replace(/VEVO$/, "").trim(),
  };
}

// as Cinema writes it (Newtonsoft: nulls left out, 2-space indents); the video's own audio: no offset
export function cinemaConfig(video: {
  id: string;
  title: string | null;
  channel: string | null;
  seconds: number | null;
}): string {
  return JSON.stringify(
    {
      videoID: video.id,
      title: video.title ?? undefined,
      author: video.channel ?? undefined,
      duration: video.seconds === null ? undefined : Math.round(video.seconds),
      offset: 0,
      configByMapper: true,
    },
    null,
    2,
  );
}
