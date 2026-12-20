// The Rendering tab's jobs, as its panel shows them.
import type { CodecChoice } from "./codecs.ts";
import type { RenderProgress } from "./render.ts";
import { videoBitrate, type Quality, type VideoCodec } from "./spec.ts";

export type RenderStatus =
  | { kind: "waiting" }
  | { kind: "loading" }
  | { kind: "mixing" }
  | { kind: "rendering"; done: number; total: number; speed: number }
  | { kind: "done" }
  | { kind: "failed"; error: string };

export interface RenderJob {
  id: number;
  title: string;
  // the video's file name, once it renders
  file: string;
  // the chosen folder's name it went to; none in the private folder, saved from there
  folder: string | null;
  status: RenderStatus;
}

export interface RenderQueueView {
  jobs: RenderJob[];
  running: boolean;
  // the open replay can be added
  canAdd: boolean;
  // for videos added from now on
  height: number;
  fps: number;
  codec: VideoCodec;
  codecs: CodecChoice[] | null;
  quality: Quality;
  customKbps: number | null;
  seconds: number | null;
  // the chosen folder's name
  folder: string | null;
  canPickFolder: boolean;
}

export function statusOf(progress: RenderProgress): RenderStatus {
  if (progress.phase === "mixing" || progress.phase === "audio")
    return { kind: "mixing" };
  const done = progress.phase === "finishing" ? progress.total : progress.done;
  return {
    kind: "rendering",
    done,
    total: progress.total,
    speed: progress.speed ?? 0,
  };
}

export function savedFromHere(job: RenderJob): boolean {
  return job.status.kind === "done" && !job.folder;
}

// what Clear finished removes: videos to save stay
export function isFinished(job: RenderJob): boolean {
  return (
    job.status.kind === "failed" || (job.status.kind === "done" && !!job.folder)
  );
}

export function codecOf(view: RenderQueueView): VideoCodec {
  return !view.codecs || view.codecs.some((c) => c.codec === view.codec)
    ? view.codec
    : "h264";
}

export function bitrateOf(view: RenderQueueView): number {
  return videoBitrate(view.height, view.fps, view.quality, view.customKbps);
}
