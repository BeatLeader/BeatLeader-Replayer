// Vivify's VideoPlayers: each clip in a muted video element, its frames copied into the textures that show it.
import type { Vivify, Clip, VideoStats } from "./vivify.ts";

// Each clip plays in a muted video element kept on its clip time as Vivify's VideoPlayerSyncController keeps it (a seek past 0.2 s of drift).
export function playVideos(vivify: Vivify, isCurrent: () => boolean) {
  if (vivify.player.vivify_video_clip_type(0) === undefined) return;
  const clips = new Map<number | string, Clip | null>();
  const stats: VideoStats = (vivify.info!.video = {
    path: "video",
    frames: 0,
    copies: 0,
    copyMs: 0,
    maxCopyMs: 0,
    bitmaps: 0,
    bitmapCallMs: 0,
    maxBitmapCallMs: 0,
    bitmapWaitMs: 0,
    error: null,
  });
  // without frame callbacks every animation frame counts as a new frame
  const callbacks =
    typeof HTMLVideoElement !== "undefined" &&
    "requestVideoFrameCallback" in HTMLVideoElement.prototype;
  const open = (clip: number): Clip | null => {
    const bytes = vivify.player.vivify_video_clip(clip);
    if (!bytes) return null;
    const type = vivify.player.vivify_video_clip_type(clip) || "webm";
    const url = URL.createObjectURL(
      new Blob([bytes as Uint8Array<ArrayBuffer>], { type: `video/${type}` }),
    );
    const video = document.createElement("video");
    video.muted = true;
    video.playsInline = true;
    video.preload = "auto";
    video.src = url;
    const c: Clip = {
      el: video,
      url,
      last: null,
      frame: 0,
      copied: new Map(),
      bitmap: null,
      bitmapFrame: -1,
      pending: false,
      closed: false,
      perTick: !callbacks,
      cbAt: null,
    };
    if (callbacks) {
      const onFrame = () => {
        c.frame++;
        c.cbAt = video.currentTime;
        stats.frames++;
        if (!c.closed) video.requestVideoFrameCallback(onFrame);
      };
      video.requestVideoFrameCallback(onFrame);
      const fresh = () => {
        c.frame++;
        c.cbAt = video.currentTime;
      };
      video.addEventListener("seeked", fresh);
      video.addEventListener("loadeddata", fresh);
    }
    return c;
  };
  const timed = <T>(
    fn: () => T,
    key: "copyMs" | "bitmapCallMs",
    maxKey: "maxCopyMs" | "maxBitmapCallMs",
  ): T => {
    const t0 = performance.now();
    const r = fn();
    const ms = performance.now() - t0;
    stats[key] += ms;
    stats[maxKey] = Math.max(stats[maxKey], ms);
    return r;
  };
  // The 'external' path: the element imported as an external texture; a validation error turns it off (the bitmap path then).
  const external: {
    pipes: Map<GPUTextureFormat, GPURenderPipeline>;
    sampler: GPUSampler | null;
    broken: boolean;
  } = { pipes: new Map(), sampler: null, broken: false };
  const EXTERNAL_WGSL = `
@group(0) @binding(0) var src: texture_external;
@group(0) @binding(1) var smp: sampler;
struct V { @builtin(position) p: vec4f, @location(0) uv: vec2f };
@vertex fn vs(@builtin(vertex_index) i: u32) -> V {
	let x = f32((i << 1u) & 2u);
	let y = f32(i & 2u);
	var o: V;
	o.p = vec4f(x * 2.0 - 1.0, y * 2.0 - 1.0, 0.0, 1.0);
	o.uv = vec2f(x, y);
	return o;
}
fn lin(c: vec3f) -> vec3f { return select(pow((c + 0.055) / 1.055, vec3f(2.4)), c / 12.92, c <= vec3f(0.04045)); }
@fragment fn fs(v: V) -> @location(0) vec4f { return textureSampleBaseClampToEdge(src, smp, v.uv); }
@fragment fn fs_srgb(v: V) -> @location(0) vec4f { let c = textureSampleBaseClampToEdge(src, smp, v.uv); return vec4f(lin(c.rgb), c.a); }`;
  const drawExternal = (
    video: HTMLVideoElement,
    texture: number,
  ): string | undefined => {
    const device: GPUDevice | null | undefined = vivify.player.gpu_device();
    const target: GPUTexture | null | undefined =
      vivify.player.vivify_video_texture(texture);
    if (
      !device ||
      !target ||
      typeof device.importExternalTexture !== "function"
    )
      return "no GPUDevice.importExternalTexture";
    let ext: GPUExternalTexture;
    try {
      ext = device.importExternalTexture({ source: video });
    } catch (e) {
      return String((e as Error)?.message || e);
    }
    let pipe = external.pipes.get(target.format);
    if (!pipe) {
      const module = device.createShaderModule({
        label: "vivify video external",
        code: EXTERNAL_WGSL,
      });
      const srgb = String(target.format).endsWith("-srgb");
      pipe = device.createRenderPipeline({
        label: "vivify video external",
        layout: "auto",
        vertex: { module, entryPoint: "vs" },
        fragment: {
          module,
          entryPoint: srgb ? "fs_srgb" : "fs",
          targets: [{ format: target.format }],
        },
        primitive: { topology: "triangle-list" },
      });
      external.pipes.set(target.format, pipe);
      external.sampler =
        external.sampler ||
        device.createSampler({ magFilter: "linear", minFilter: "linear" });
    }
    device.pushErrorScope("validation");
    const group = device.createBindGroup({
      layout: pipe.getBindGroupLayout(0),
      entries: [
        { binding: 0, resource: ext },
        { binding: 1, resource: external.sampler! },
      ],
    });
    const enc = device.createCommandEncoder({
      label: "vivify video external",
    });
    const pass = enc.beginRenderPass({
      colorAttachments: [
        {
          view: target.createView(),
          loadOp: "clear",
          clearValue: [0, 0, 0, 0],
          storeOp: "store",
        },
      ],
    });
    pass.setPipeline(pipe);
    pass.setBindGroup(0, group);
    pass.draw(3);
    pass.end();
    device.queue.submit([enc.finish()]);
    device.popErrorScope().then((err) => {
      if (err && !external.broken) {
        external.broken = true;
        stats.error = err.message;
        console.warn(
          "Vivify video: the external-texture draw failed; copying ImageBitmaps of the frames",
          err.message,
        );
      }
    });
    return undefined;
  };
  const copy = (clip: Clip, texture: number): number | undefined => {
    const video = clip.el;
    if (stats.path === "external" && external.broken) stats.path = "bitmap";
    if (stats.path === "external") {
      const err = timed(
        () => drawExternal(video, texture),
        "copyMs",
        "maxCopyMs",
      );
      if (err === undefined) {
        stats.copies++;
        return clip.frame;
      }
      console.info(
        `Vivify video: no external-texture import (${err}); copying ImageBitmaps of the frames`,
      );
      stats.error = err;
      stats.path = "bitmap";
    }
    if (stats.path === "video") {
      const err = timed(
        () =>
          vivify.player.vivify_video_frame(
            texture,
            video,
            video.videoWidth,
            video.videoHeight,
          ),
        "copyMs",
        "maxCopyMs",
      );
      if (err === undefined) {
        stats.copies++;
        return clip.frame;
      }
      console.info(
        `Vivify video: the browser does not copy video elements (${err}); drawing an imported external texture of the element`,
      );
      stats.error = err;
      stats.path = "external";
      return copy(clip, texture);
    }
    // an ImageBitmap, not a canvas: cheaper in Firefox (one in flight per clip)
    let held = clip.copied.get(texture);
    if (clip.bitmap && (held === undefined || clip.bitmapFrame > held)) {
      const b = clip.bitmap;
      const err = timed(
        () => vivify.player.vivify_video_frame(texture, b, b.width, b.height),
        "copyMs",
        "maxCopyMs",
      );
      if (err !== undefined) {
        if (stats.error !== err)
          console.warn("Vivify video: the frame copy failed", err);
        stats.error = err;
      } else stats.copies++;
      held = clip.bitmapFrame;
    }
    if (!clip.pending && clip.bitmapFrame !== clip.frame) {
      clip.pending = true;
      const frame = clip.frame;
      const asked = performance.now();
      const request = timed(
        () => createImageBitmap(video),
        "bitmapCallMs",
        "maxBitmapCallMs",
      );
      request.then(
        (b) => {
          clip.pending = false;
          stats.bitmaps++;
          stats.bitmapWaitMs += performance.now() - asked;
          if (clip.closed) return b.close();
          if (clip.bitmap) clip.bitmap.close();
          clip.bitmap = b;
          clip.bitmapFrame = frame;
        },
        () => (clip.pending = false),
      );
    }
    return held;
  };
  const sync = (clip: Clip, time: number, playing: boolean, now: number) => {
    const video = clip.el;
    const rate =
      clip.last && now > clip.last.now
        ? (time - clip.last.time) / ((now - clip.last.now) / 1000)
        : 0;
    clip.last = { now, time };
    const running = playing && rate > 0.05;
    const drift = Math.abs(video.currentTime - time);
    if (running) {
      const r = Math.min(16, Math.max(0.0625, rate));
      if (Math.abs(video.playbackRate - r) > 0.05 * r) video.playbackRate = r;
      if (drift > 0.2 && !video.seeking) video.currentTime = time;
      if (video.paused) video.play().catch(() => {});
    } else {
      if (!video.paused) video.pause();
      if (drift > 0.004 && !video.seeking) video.currentTime = time;
    }
  };
  const tick = () => {
    if (!isCurrent()) {
      for (const clip of clips.values()) {
        if (!clip) continue;
        clip.closed = true;
        if (clip.bitmap) clip.bitmap.close();
        clip.bitmap = null;
        clip.el.pause();
        clip.el.removeAttribute("src");
        clip.el.load();
        URL.revokeObjectURL(clip.url);
      }
      return;
    }
    let frames: [number, number, number, boolean][] = [];
    try {
      frames = JSON.parse(vivify.player.vivify_video_frames());
    } catch {}
    const now = performance.now();
    // One element per clip and clip time, synced once per animation frame (synced per player it saw no time pass and kept seeking).
    const groups = new Map<
      number | string,
      { clip: number; time: number; playing: boolean; textures: number[] }
    >();
    const slots = new Map<number, number[]>();
    for (const [clip, texture, time, playing] of frames) {
      let times = slots.get(clip);
      if (!times) slots.set(clip, (times = []));
      let n = times.findIndex((t) => Math.abs(t - time) < 0.001);
      if (n < 0) n = times.push(time) - 1;
      const key = n ? `${clip}/${n}` : clip;
      const g = groups.get(key);
      if (g) g.textures.push(texture);
      else groups.set(key, { clip, time, playing, textures: [texture] });
    }
    const shown = new Set<number | string>();
    for (const [key, group] of groups) {
      let clip = clips.get(key);
      if (clip === undefined) clips.set(key, (clip = open(group.clip)));
      if (!clip) continue;
      // Firefox reads a time sent before the metadata with readyState 0, not seeking.
      if (
        !clip.perTick &&
        clip.cbAt !== null &&
        clip.el.readyState >= 2 &&
        !clip.el.paused &&
        !clip.el.seeking &&
        Math.abs(clip.el.currentTime - clip.cbAt) > 0.5
      ) {
        clip.perTick = true;
        stats.perTick = true;
      }
      if (clip.perTick) clip.frame++;
      shown.add(key);
      sync(clip, group.time, group.playing, now);
      for (const texture of group.textures) {
        if (
          clip.el.readyState >= 2 &&
          clip.copied.get(texture) !== clip.frame
        ) {
          const held = copy(clip, texture);
          if (held !== undefined) clip.copied.set(texture, held);
        }
      }
    }
    for (const [key, c] of clips)
      if (c && !shown.has(key) && !c.el.paused) c.el.pause();
    vivify.scheduleFrame(tick);
  };
  vivify.scheduleFrame(tick);
}
