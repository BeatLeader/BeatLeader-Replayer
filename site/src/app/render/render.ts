// A video of the loaded replay: frames drawn on a clock of their own as fast as the GPU and the encoder go (never in
// real time), the sound mixed offline (./mix.ts), both encoded by WebCodecs and written as an MP4 (./mp4.ts).
import { bsr, page } from "../page/state.ts";
import { encodeAudio } from "./audio-encoder.ts";
import { videoConfig } from "./codecs.ts";
import { HeldPage, renderable, replayEnd } from "./frames.ts";
import { mix } from "./mix.ts";
import { Mp4Muxer } from "./mp4.ts";
import { Nv12Frames } from "./nv12-frames.ts";
import { VideoOutput, type VideoDestination } from "./output.ts";
import {
  bitrate as presetBitrate,
  sizeOfHeight,
  type VideoCodec,
} from "./spec.ts";
import { dequeued, nextTask } from "./tasks.ts";

const KEYFRAME_SECONDS = 2;
const VIDEO_QUEUE = 4;
const PROGRESS_MS = 250;

export interface RenderOptions {
  height?: number;
  fps?: number;
  codec?: VideoCodec;
  // bits per second; the High preset's by default
  bitrate?: number;
  // song times; the replay's start and its end (or fail) by default
  from?: number;
  until?: number;
  to?: VideoDestination;
  name?: string;
  onProgress?: (progress: RenderProgress) => void;
  signal?: AbortSignal;
}

export interface RenderProgress {
  phase: "mixing" | "audio" | "rendering" | "finishing";
  // seconds of video
  done: number;
  total: number;
  speed?: number;
}

export interface RenderResult {
  file: Blob;
  // the private folder's file could not be written
  memory: boolean;
  width: number;
  height: number;
  fps: number;
  frames: number;
  codec: string;
  hardware: string;
  audio: string;
  hits: number;
  reordered: number;
  ms: { mix: number; audio: number; video: number; total: number };
}

export async function renderVideo(
  options: RenderOptions = {},
): Promise<RenderResult> {
  const load = renderable();
  if (!load) throw new Error("No replay to render.");
  const fps = options.fps ?? 60;
  const [width, height] = sizeOfHeight(options.height ?? 1080);
  const speed = page.song.speed || 1;
  const end = replayEnd(load);
  const from = options.from ?? load.startTime ?? 0;
  const until = Math.min(options.until ?? end, end);
  const total = Math.max(0, (until - from) / speed);
  const frames = Math.max(1, Math.ceil(total * fps));
  const report = (progress: RenderProgress) => {
    bsr.render = progress;
    if (options.onProgress) options.onProgress(progress);
  };

  const held = new HeldPage(load, { soundDelay: 0, showFps: false });
  const begun = performance.now();
  let output: VideoOutput | null = null;
  let encoder: VideoEncoder | null = null;
  let muxer: Mp4Muxer | null = null;
  let nv12: Nv12Frames | null = null;
  // the encoder's or the muxer's: told over what it caused
  let failure: unknown = null;
  try {
    report({ phase: "mixing", done: 0, total });
    const { buffer, hits } = await mix(from, until, speed);
    const mixed = performance.now();
    const audio = await encodeAudio(buffer, (done) =>
      report({ phase: "audio", done: done * total, total }),
    );
    const audioDone = performance.now();

    const config = await videoConfig(
      options.codec ?? "h264",
      width,
      height,
      fps,
      options.bitrate ?? presetBitrate(width, height, fps, "high"),
    );
    const out = await VideoOutput.open(
      options.to ?? "opfs",
      options.name ?? "render.mp4",
    );
    output = out;
    const mp4 = new Mp4Muxer(out, audio, {
      codec: config.codec,
      width,
      height,
      fps,
      frames,
    });
    muxer = mp4;
    const videoEncoder = new VideoEncoder({
      output(chunk, metadata) {
        try {
          mp4.video(chunk, metadata);
        } catch (e) {
          failure ??= e;
        }
      },
      error(e) {
        failure ??= e;
      },
    });
    encoder = videoEncoder;
    videoEncoder.configure(config);

    await held.draw(width, height, from);
    const source = new Nv12Frames(width, height, fps);
    nv12 = source;
    const encodeNext = async () => {
      const { frame, keyFrame } = await source.next();
      try {
        videoEncoder.encode(frame, { keyFrame });
      } finally {
        frame.close();
      }
      if (videoEncoder.encodeQueueSize > VIDEO_QUEUE)
        await dequeued(videoEncoder, VIDEO_QUEUE);
      if (out.full) await out.flush();
    };
    const started = performance.now();
    let reported = 0;
    for (let k = 0; k < frames; k++) {
      if (failure) throw failure;
      if (options.signal && options.signal.aborted)
        throw new DOMException("The render was cancelled.", "AbortError");
      if (page.load !== load) throw new Error("Another replay was opened.");
      const video = k / fps;
      await held.frame(from + video * speed, video, k ? 1 / fps : 0);
      source.drawn(Math.round(video * 1e6), k % (fps * KEYFRAME_SECONDS) === 0);
      if (source.full) await encodeNext();
      else await nextTask();
      const now = performance.now();
      if (now - reported >= PROGRESS_MS) {
        reported = now;
        report({
          phase: "rendering",
          done: video,
          total,
          speed: video / Math.max(1e-3, (now - started) / 1000),
        });
      }
    }
    while (source.pending && !failure) await encodeNext();
    if (!failure) await videoEncoder.flush();
    if (failure) throw failure;
    videoEncoder.close();
    if (!mp4.started) throw new Error("The encoder gave no frames.");
    report({ phase: "finishing", done: total, total });
    await mp4.finish();
    const file = await out.close();
    output = null;
    const finished = performance.now();
    const result: RenderResult = {
      file,
      memory: out.memory,
      width,
      height,
      fps,
      frames,
      codec: config.codec,
      hardware: config.hardwareAcceleration || "",
      audio: audio ? audio.codec : "",
      hits,
      reordered: mp4.reordered,
      ms: {
        mix: Math.round(mixed - begun),
        audio: Math.round(audioDone - mixed),
        video: Math.round(finished - started),
        total: Math.round(finished - begun),
      },
    };
    bsr.renderResult = result;
    return result;
  } catch (e) {
    if (encoder && encoder.state !== "closed") encoder.close();
    if (output) await output.abort();
    throw failure ?? e;
  } finally {
    muxer?.free();
    nv12?.stop();
    held.restore();
  }
}
