// yt-dlp's "ERROR: [youtube] <id>:" prefix dropped
export function proxyText(text: string, status: number): string {
  const reason = text
    .trim()
    .replace(/^ERROR:\s*(\[[^\]]*\]\s*)?([^:\s]+:\s*)?/i, "");
  return (reason || `HTTP ${status}`).slice(0, 200);
}
