// The Rendering tab (crates/bsr-app's render queue): replays rendered one at a time, each in a frame of its own
// (./job-frame.ts) whatever the page opens meanwhile, into the folder the user chose or else the site's private folder,
// saved from there.
import type { Notify } from "../../islands/chrome/types.ts";
import type { Reactive } from "../library/custom-levels.ts";
import { reopenQuery } from "../page/navigation.ts";
import { bsr, page, type Load } from "../page/state.ts";
import { downloadFile } from "./download.ts";
import {
  folderPicker,
  keepFolder,
  keptFolder,
  mayWrite,
  type FolderHandle,
} from "./folders.ts";
import {
  bitrateOf,
  codecOf,
  isFinished,
  statusOf,
  type RenderJob,
  type RenderQueueView,
} from "./jobs.ts";
import { videoCodecs } from "./codecs.ts";
import { renderable, replayEnd } from "./frames.ts";
import { renderInFrame } from "./job-frame.ts";
import { fileName, freeName, titleOf } from "./names.ts";
import { privateFolder, type VideoDestination } from "./output.ts";
import { storedNumber, storedString } from "./prefs.ts";
import {
  BITRATE_MAX_KBPS,
  BITRATE_MIN_KBPS,
  FRAME_RATES,
  HEIGHTS,
  QUALITIES,
  VIDEO_CODECS,
  bitrate,
  sizeOfHeight,
  type Quality,
  type VideoCodec,
} from "./spec.ts";
import { addStored, deleteStored, readStored } from "./stored-videos.ts";

const HEIGHT_KEY = "bsr.render.height";
const FPS_KEY = "bsr.render.fps";
const QUALITY_KEY = "bsr.render.quality";
const CODEC_KEY = "bsr.render.codec";
const BITRATE_KEY = "bsr.render.bitrate";
const ICON = "clapperboard";

interface Spec {
  // what opens the replay in the job's frame: its page query, else its files
  query: string | null;
  files: File[] | null;
  height: number;
  fps: number;
  codec: VideoCodec;
  // bits per second
  bitrate: number;
  // the finished video in the private folder (stored) or memory
  video: Blob | null;
  stored: boolean;
}

interface FileOf {
  folder: FileSystemDirectoryHandle;
  name: string;
}

interface Target {
  to: VideoDestination;
  name: string;
  // the chosen folder's name; null for the private folder (or memory)
  folderName: string | null;
  // removed when the render stops
  file: FileOf | null;
}

function unrenderable(load: Load | null): string | null {
  if (!load || !load.session) return "Open a replay to add it here.";
  if (load.live) return "A live stream can't be rendered.";
  if (load.preview) return "Open a replay to add it here.";
  return null;
}

function storedKbps(): number | null {
  const kbps = Number(localStorage.getItem(BITRATE_KEY));
  return kbps >= BITRATE_MIN_KBPS && kbps <= BITRATE_MAX_KBPS ? kbps : null;
}

// the open replay's length as a video
function videoSeconds(): number | null {
  const load = renderable();
  if (!load) return null;
  const seconds =
    (replayEnd(load) - (load.startTime ?? 0)) / (page.song.speed || 1);
  return seconds > 0 ? seconds : null;
}

function errorText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

export class RenderQueue {
  readonly view: RenderQueueView;
  readonly #notify: Notify;
  readonly #specs = new Map<number, Spec>();
  #lastId = 0;
  // Pause holds the queue: jobs added later wait for Start
  #held = false;
  #abort: AbortController | null = null;
  #current = 0;
  #folder: FolderHandle | null = null;
  #asking: Promise<unknown> = Promise.resolve();
  // the kept folder and videos, read at the tab's first use (no storage touched before)
  #restored: Promise<void> | null = null;
  // the height and rate the codecs were asked for
  #probed = "";

  constructor(reactive: Reactive, notify: Notify) {
    this.view = reactive<RenderQueueView>({
      jobs: [],
      running: false,
      canAdd: false,
      height: storedNumber(HEIGHT_KEY, HEIGHTS, 1080),
      fps: storedNumber(FPS_KEY, FRAME_RATES, 60),
      codec: storedString(CODEC_KEY, VIDEO_CODECS, "h264"),
      codecs: null,
      quality: storedString(QUALITY_KEY, QUALITIES, "high"),
      customKbps: storedKbps(),
      seconds: null,
      folder: null,
      canPickFolder: !!folderPicker(),
    });
    this.#notify = notify;
  }

  // the open replay, as the panel shows it
  refresh() {
    void this.#restore();
    this.view.canAdd = unrenderable(page.load) === null;
    this.view.seconds = videoSeconds();
    this.#probe();
  }

  add() {
    void this.#restore();
    const load = page.load;
    const problem = unrenderable(load);
    if (!load || problem) {
      this.#notify(problem!, ICON);
      return;
    }
    const files = load.loader.files ?? null;
    const query = files ? null : reopenQuery(load);
    if (!files && !query) {
      this.#notify("This replay can't be rendered.", ICON);
      return;
    }
    const { height, fps } = this.view;
    this.#push(
      {
        title: titleOf(load),
        file: "",
        folder: null,
        status: { kind: "waiting" },
      },
      {
        query,
        files,
        height,
        fps,
        codec: codecOf(this.view),
        bitrate: bitrateOf(this.view),
        video: null,
        stored: false,
      },
    );
    if (!this.#held) this.start();
  }

  // a click: the folder's permission may be asked
  start() {
    this.#held = false;
    const folder = this.#folder;
    if (folder && folder.requestPermission)
      this.#asking = folder
        .requestPermission({ mode: "readwrite" })
        .catch(() => "denied");
    void this.#run();
  }

  pause() {
    this.#held = true;
    this.#abort?.abort();
  }

  // a running job stops first; a video in the private folder is deleted
  remove(id: number) {
    if (id === this.#current) this.#abort?.abort();
    const jobs = this.view.jobs;
    const at = jobs.findIndex((job) => job.id === id);
    if (at < 0) return;
    const [job] = jobs.splice(at, 1);
    const spec = this.#specs.get(id);
    this.#specs.delete(id);
    if (spec?.stored) void deleteStored(job.file);
  }

  retry(id: number) {
    const job = this.view.jobs.find((j) => j.id === id);
    if (!job || job.status.kind !== "failed") return;
    job.status = { kind: "waiting" };
    if (!this.#held) this.start();
  }

  clearFinished() {
    for (const job of [...this.view.jobs])
      if (isFinished(job)) this.remove(job.id);
  }

  save(id: number) {
    const job = this.view.jobs.find((j) => j.id === id);
    const video = this.#specs.get(id)?.video;
    if (job && video) downloadFile(video, job.file);
  }

  setHeight(height: number) {
    this.view.height = height;
    localStorage.setItem(HEIGHT_KEY, String(height));
    this.#probe();
  }

  setFps(fps: number) {
    this.view.fps = fps;
    localStorage.setItem(FPS_KEY, String(fps));
    this.#probe();
  }

  setCodec(codec: VideoCodec) {
    this.view.codec = codec;
    localStorage.setItem(CODEC_KEY, codec);
  }

  // Custom keeps its bitrate, else starts at the one chosen so far
  setQuality(quality: Quality) {
    if (quality === "custom" && this.view.customKbps === null)
      this.#keepKbps(Math.round(bitrateOf(this.view) / 1000));
    this.view.quality = quality;
    localStorage.setItem(QUALITY_KEY, quality);
  }

  setBitrate(kbps: number) {
    this.#keepKbps(kbps);
    this.setQuality("custom");
  }

  #keepKbps(kbps: number) {
    const kept = Math.min(BITRATE_MAX_KBPS, Math.max(BITRATE_MIN_KBPS, kbps));
    this.view.customKbps = kept;
    localStorage.setItem(BITRATE_KEY, String(kept));
  }

  #probe() {
    const { height: h, fps } = this.view;
    const key = `${h}@${fps}`;
    if (key === this.#probed) return;
    this.#probed = key;
    const [width, height] = sizeOfHeight(h);
    void videoCodecs(width, height, fps, bitrate(width, height, fps, "high"))
      .catch(() => [])
      .then((codecs) => {
        if (this.#probed === key) this.view.codecs = codecs;
      });
  }

  async pickFolder() {
    const picker = folderPicker();
    if (!picker) return;
    void this.#restore();
    try {
      this.#setFolder(await picker({ id: "bsr-renders", mode: "readwrite" }));
    } catch (e) {
      if (!(e instanceof DOMException && e.name === "AbortError"))
        this.#notify(`Couldn't use that folder: ${errorText(e)}`, ICON);
    }
  }

  forgetFolder() {
    this.#setFolder(null);
  }

  #setFolder(folder: FolderHandle | null) {
    this.#folder = folder;
    this.view.folder = folder ? folder.name : null;
    keepFolder(folder);
  }

  #push(job: Omit<RenderJob, "id">, spec: Spec) {
    const id = ++this.#lastId;
    this.#specs.set(id, spec);
    this.view.jobs.push({ id, ...job });
  }

  async #run() {
    if (this.view.running) return;
    this.view.running = true;
    try {
      for (;;) {
        const job = this.view.jobs.find((j) => j.status.kind === "waiting");
        if (this.#held || !job) break;
        await this.#render(job);
      }
    } finally {
      this.view.running = false;
    }
  }

  async #render(job: RenderJob) {
    const spec = this.#specs.get(job.id)!;
    const abort = new AbortController();
    this.#abort = abort;
    this.#current = job.id;
    let file: FileOf | null = null;
    try {
      job.status = { kind: "loading" };
      const target = await this.#target(job.title);
      file = target.file;
      job.file = target.name;
      job.folder = target.folderName;
      const result = await renderInFrame(
        {
          query: spec.query,
          files: spec.files,
          height: spec.height,
          fps: spec.fps,
          codec: spec.codec,
          bitrate: spec.bitrate,
          to: target.to,
          name: target.name,
        },
        abort.signal,
        (progress) => {
          bsr.render = progress;
          job.status = statusOf(progress);
        },
      );
      bsr.renderResult = result;
      if (!target.folderName) {
        spec.video = result.file;
        spec.stored = !result.memory;
        if (spec.stored) addStored(target.name, job.title);
        else if (file) await file.folder.removeEntry(file.name).catch(() => {});
      }
      job.status = { kind: "done" };
      this.#notify(`Video ready: ${job.file}`, ICON);
    } catch (e) {
      if (file) await file.folder.removeEntry(file.name).catch(() => {});
      if (abort.signal.aborted) job.status = { kind: "waiting" };
      else {
        const error = errorText(e);
        job.status = { kind: "failed", error };
        this.#notify(`Couldn't render ${job.title}: ${error}`, ICON);
      }
    } finally {
      this.#abort = null;
      this.#current = 0;
    }
  }

  // The chosen folder when it may be written, else the private folder (else memory).
  async #target(title: string): Promise<Target> {
    await this.#restore();
    await this.#asking;
    const chosen = this.#folder;
    if (chosen) {
      if (await mayWrite(chosen)) {
        const name = await freeName(chosen, fileName(title));
        const to = await chosen.getFileHandle(name, { create: true });
        return {
          to,
          name,
          folderName: chosen.name,
          file: { folder: chosen, name },
        };
      }
      this.#notify(
        `No access to the folder ${chosen.name}: the video stays here to save.`,
        ICON,
      );
    }
    const folder = await privateFolder();
    const name = await freeName(folder, fileName(title));
    return {
      to: folder ? "opfs" : "memory",
      name,
      folderName: null,
      file: folder ? { folder, name } : null,
    };
  }

  #restore(): Promise<void> {
    this.#restored ??= this.#read();
    return this.#restored;
  }

  // The chosen folder (one picked meanwhile stays), and the videos still to save.
  async #read() {
    const folder = await keptFolder();
    if (folder && !this.#folder) {
      this.#folder = folder;
      this.view.folder = folder.name;
    }
    await readStored((file, title, video) =>
      this.#push(
        { title, file, folder: null, status: { kind: "done" } },
        {
          query: null,
          files: null,
          height: 0,
          fps: 0,
          codec: "h264",
          bitrate: 0,
          video,
          stored: true,
        },
      ),
    );
  }
}
