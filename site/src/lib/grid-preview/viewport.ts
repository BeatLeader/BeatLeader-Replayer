export interface TimelinePreviewTarget {
  setTimelinePreview(
    time: number,
    x: number,
    y: number,
    width: number,
    height: number,
    beatLength?: number,
  ): void;
  clearTimelinePreview(): void;
}

export function canvasPixelRect(
  box: HTMLElement,
  canvas?: HTMLCanvasElement | null,
): [number, number, number, number] | null {
  const c =
    canvas ?? (document.getElementById("view") as HTMLCanvasElement | null);
  if (!c || c.width === 0 || c.height === 0) return null;
  if (
    !canvas &&
    document.documentElement.classList.contains("overlay") &&
    document.documentElement.classList.contains("collapsed")
  )
    return null;
  const cr = c.getBoundingClientRect();
  if (cr.width <= 0 || cr.height <= 0) return null;
  const br = box.getBoundingClientRect();
  if (br.width <= 0 || br.height <= 0) return null;
  if (
    br.left < cr.left - 1 ||
    br.right > cr.right + 1 ||
    br.top < cr.top - 1 ||
    br.bottom > cr.bottom + 1
  )
    return null;
  const sx = c.width / cr.width;
  const sy = c.height / cr.height;
  const x = Math.round((br.left - cr.left) * sx);
  const y = Math.round((br.top - cr.top) * sy);
  const w = Math.round(br.width * sx);
  const h = Math.round(br.height * sy);
  if (w < 2 || h < 2) return null;
  return [Math.max(0, x), Math.max(0, y), w, h];
}
