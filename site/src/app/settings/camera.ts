// The free camera (A-Frame look-controls / wasd-controls behaviour, in three.js space) and the first-person switch.
import { asIs, type Reactive } from "../library/custom-levels.ts";
import type { ViewerSettings as Shell } from "../pkg/bsr_web.js";

export type Notify = (text: string, icon: string) => void;

export interface CameraView {
  active: boolean;
  preview: boolean;
  saved: boolean;
  freePose: Required<CameraPose>;
}

export type CameraPreset = "left" | "center" | "right";

export interface CameraPose {
  px?: number;
  py?: number;
  pz?: number;
  rx?: number;
  ry?: number;
}

interface CameraHost {
  shell: Shell;
  run(result: string): [string, string] | null;
  player: {
    set_free_camera(
      x: number,
      y: number,
      z: number,
      yaw: number,
      pitch: number,
      fov: number,
    ): void;
    snap_camera(): void;
  };
  savedCamera(): boolean;
  previewHint?(shown: boolean): void;
}

export class Camera {
  readonly view: CameraView;
  readonly #host: CameraHost;
  fovOverride: number | null = null;
  #lastDrawnPose: ArrayLike<number> = [];

  constructor(host: CameraHost, notify: Notify, reactive: Reactive = asIs) {
    this.#host = host;
    this.view = reactive({
      active: false,
      preview: false,
      saved: false,
      freePose: this.getPose(),
    });
    const shell = host.shell;
    const canvas = document.getElementById("view")!;
    const inEditor = () => !!canvas.closest("#editorRoot");
    document.addEventListener("keydown", (event) => {
      if (inEditor()) return;
      const notice = this.#step(
        shell.camera_key_down(
          event.code,
          event.keyCode,
          event.shiftKey,
          event.metaKey,
          document.activeElement === document.body,
        ),
      );
      if (notice) notify(...notice);
    });
    document.addEventListener("keyup", (e) => shell.camera_key_up(e.code));
    window.addEventListener("blur", () => shell.camera_blur());
    // look-controls: the mouse drags 0.002 rad per px; one finger 2π per screen width at half rate the other way; two pinch
    canvas.addEventListener("mousedown", (e) => {
      if (!inEditor()) shell.camera_mouse_down(e.button, e.clientX, e.clientY);
    });
    window.addEventListener("mousemove", (e) => {
      if (!inEditor()) shell.camera_mouse_move(e.clientX, e.clientY);
    });
    window.addEventListener("mouseup", () => shell.camera_mouse_up());
    const points = (touches: TouchList) =>
      Float64Array.from([...touches].flatMap((t) => [t.pageX, t.pageY]));
    canvas.addEventListener("touchstart", (e) => {
      if (!inEditor()) shell.camera_touch_start(points(e.targetTouches));
    });
    window.addEventListener("touchmove", (event) => {
      if (!inEditor())
        shell.camera_touch_move(
          points(event.touches),
          canvas.clientWidth,
          canvas.clientHeight,
        );
    });
    window.addEventListener("touchend", () => shell.camera_touch_end());
    this.refresh();
  }

  refresh() {
    const shell = this.#host.shell;
    const preview = shell.camera_preview();
    if (preview !== this.view.preview) this.#host.previewHint?.(preview);
    this.view.active = shell.camera_active();
    this.view.preview = preview;
    this.view.saved = this.#host.savedCamera();
    this.#updateFreePose();
  }

  #updateFreePose() {
    Object.assign(this.view.freePose, this.getPose());
  }

  #step(result: string): [string, string] | null {
    const notice = this.#host.run(result);
    this.refresh();
    return notice;
  }

  active(): boolean {
    return this.#host.shell.camera_active();
  }

  setPov(on: boolean, keepValue: boolean) {
    this.#step(this.#host.shell.camera_set_pov(on, keepValue));
  }

  togglePov() {
    this.#step(this.#host.shell.camera_toggle_pov());
  }

  setPreview(on: boolean) {
    this.#step(this.#host.shell.camera_set_preview(!!on));
  }

  mode(pov: boolean) {
    if (this.active() !== pov) this.togglePov();
  }

  preset(which: CameraPreset) {
    this.#step(this.#host.shell.camera_preset(which));
  }

  save() {
    this.#step(this.#host.shell.camera_save());
  }

  restore() {
    this.#step(this.#host.shell.camera_restore());
  }

  toHead() {
    this.#host.shell.camera_to_head();
    this.#updateFreePose();
  }

  set rawHead(on: boolean) {
    this.#host.shell.camera_set_raw_head(on);
  }

  getPose(): Required<CameraPose> {
    const [px, py, pz, rx, ry] = this.#host.shell.camera_pose();
    return { px, py, pz, rx, ry };
  }

  setPose(pose: CameraPose) {
    const shell = this.#host.shell;
    const [x, y, z, pitch, yaw] = shell.camera_pose();
    shell.camera_set_pose(
      Float64Array.from([
        pose.px ?? x,
        pose.py ?? y,
        pose.pz ?? z,
        pose.rx ?? pitch,
        pose.ry ?? yaw,
      ]),
    );
    this.#updateFreePose();
  }

  applyFpv() {
    this.#host.run(this.#host.shell.camera_fpv());
  }

  positionQuery(): string {
    return this.#host.shell.camera_query();
  }

  update(dt: number) {
    const pose = this.#host.shell.camera_update(dt);
    if (pose) {
      this.#host.player.set_free_camera(
        pose[0],
        pose[1],
        pose[2],
        pose[3],
        pose[4],
        this.fovOverride ?? pose[5],
      );
      const last = this.#lastDrawnPose;
      if (pose.some((value, i) => value !== last[i])) this.#updateFreePose();
      this.#lastDrawnPose = pose;
    }
  }

  // After a seek the first-person camera jumps instead of smoothing.
  snap() {
    this.#host.player.snap_camera();
  }
}
