const CLASSIC = "https://replay.beatleader.com";

export function classicPlayerUrl(href: string): string {
  const url = new URL(href);
  if (!url.hostname.includes("replayer"))
    return new URL(url.pathname + url.search + url.hash, CLASSIC).href;
  url.hostname = url.hostname.replace("replayer", "replay");
  return url.href;
}
