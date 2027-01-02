// How far a download got, for the loading text. A total of 0: the server sent no length.

export interface Progress {
  received: number;
  total: number;
  files?: boolean;
}

export const noProgress = (): Progress => ({ received: 0, total: 0 });

const MB = 1024 * 1024;

const megabytes = (bytes: number) =>
  (bytes / MB).toFixed(bytes < 10 * MB ? 1 : 0);

export function progressText(progress: Progress | null | undefined): string {
  if (!progress || progress.received <= 0) return "";
  const { received, total } = progress;
  if (progress.files) return total > 1 ? `${received} / ${total} files` : "";
  if (received < MB / 10) return "";
  if (total > 0 && received <= total)
    return `${megabytes(received)} / ${megabytes(total)} MB`;
  return `${megabytes(received)} MB`;
}
