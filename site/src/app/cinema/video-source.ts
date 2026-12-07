// Another origin's URL is asked for with CORS so the engine may copy its frames.
export class VideoSource {
  readonly kind: "youtube" | "file";
  readonly id: string | null;
  readonly url: string;
  revoke: boolean;
  aspect = 16 / 9;
  ready = false;
  failed: string | null = null;
  played = false;
  destroyed = false;
  // requestVideoFrameCallback's presentedFrames: copyFrame copies each new one once
  presented = 0;
  readonly frames: number[][] = [];
  readonly video: HTMLVideoElement;

  constructor(
    url: string,
    {
      revoke = false,
      youtube = null,
    }: { revoke?: boolean; youtube?: string | null } = {},
  ) {
    this.kind = youtube ? "youtube" : "file";
    this.id = youtube;
    this.url = url;
    this.revoke = revoke;
    const video = (this.video = document.createElement("video"));
    try {
      if (
        !url.startsWith("blob:") &&
        new URL(url, location.href).origin !== location.origin
      )
        video.crossOrigin = "anonymous";
    } catch {}
    video.muted = true;
    video.playsInline = true;
    video.preload = "metadata";
    video.disablePictureInPicture = true;
    video.setAttribute("aria-hidden", "true");
    video.style.cssText =
      "display: block; width: 1px; height: 1px; pointer-events: none;";
    video.addEventListener("loadedmetadata", () => {
      if (video.videoWidth && video.videoHeight)
        this.aspect = video.videoWidth / video.videoHeight;
      this.ready = true;
    });
    video.addEventListener(
      "error",
      () =>
        (this.failed =
          `video error ${video.error ? video.error.code : ""}`.trim()),
    );
    video.addEventListener("playing", () => (this.played = true));
    const onFrame = (now: number, meta: VideoFrameCallbackMetadata) => {
      this.presented = meta.presentedFrames || this.presented + 1;
      this.frames.push([meta.expectedDisplayTime || now, meta.mediaTime]);
      if (this.frames.length > 4000) this.frames.splice(0, 1000);
      if (!this.destroyed) video.requestVideoFrameCallback(onFrame);
    };
    if (video.requestVideoFrameCallback)
      video.requestVideoFrameCallback(onFrame);
    video.src = url;
  }

  get playing(): boolean {
    return !this.video.paused;
  }

  time(): number {
    return this.video.currentTime;
  }

  play() {
    if (this.video.paused) this.video.play().catch(() => {});
  }

  pause() {
    if (!this.video.paused) this.video.pause();
  }

  seek(t: number) {
    this.video.currentTime = Math.max(0, t);
  }

  rate(r: number) {
    const q = Math.min(16, Math.max(0.0625, r));
    if (Math.abs(this.video.playbackRate - q) > 1e-4)
      this.video.playbackRate = q;
  }

  duration(): number {
    return isFinite(this.video.duration) ? this.video.duration : 0;
  }

  reopen(): VideoSource {
    const next = new VideoSource(this.url, {
      revoke: this.revoke,
      youtube: this.id,
    });
    this.revoke = false;
    return next;
  }

  destroy(keepUrl = false) {
    this.destroyed = true;
    this.video.pause();
    this.video.removeAttribute("src");
    this.video.load();
    this.video.remove();
    if (this.revoke && !keepUrl) URL.revokeObjectURL(this.url);
  }
}
