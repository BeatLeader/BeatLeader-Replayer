// The free camera (A-Frame look-controls / wasd-controls behaviour) and the first-person switch: crates/bsr-shell-play's
// camera in the engine package (./viewer.ts's shell). The free camera is kept in three.js space (saved cameras and the
// cpx.. URL params stay interchangeable with the JS player's) and handed to the engine in Unity space.
//   ?forceFpv=true   start in first person
//   ?rawHead=1       the recorded head pose as it is: no offset, smoothing or fov change (comparisons)
import {asIs, type Reactive} from './customlevels.ts';
import type {ViewerSettings as Shell} from './pkg/bsr_web.js';

export type Notify = (text: string, icon: string) => void;

// The camera as the Camera tab and the bar's first person button show it.
export interface CameraView {
	// first person (a map preview's "Player")
	active: boolean;
	// a map preview's camera
	preview: boolean;
	// a camera is saved
	saved: boolean;
}

export type CameraPreset = 'left' | 'center' | 'right';

// a pose as an embedding page sends it (three.js space)
export interface CameraPose {
	px?: number;
	py?: number;
	pz?: number;
	rx?: number;
	ry?: number;
}

interface CameraHost {
	shell: Shell;
	// runs a shell step's result: its calls, its settings writes; returns its notice
	run(result: string): [string, string] | null;
	player: {set_free_camera(x: number, y: number, z: number, yaw: number, pitch: number, fov: number): void; snap_camera(): void};
	savedCamera(): boolean;
	// the Camera tab's note on a map preview's camera
	previewHint(shown: boolean): void;
}

export class Camera {
	readonly view: CameraView;
	readonly #host: CameraHost;

	constructor(host: CameraHost, notify: Notify, reactive: Reactive = asIs) {
		this.#host = host;
		this.view = reactive({active: false, preview: false, saved: false});
		const shell = host.shell;
		document.addEventListener('keydown', e => {
			const notice = this.#step(shell.camera_key_down(e.code, e.keyCode, e.shiftKey, e.metaKey, document.activeElement === document.body));
			if (notice) notify(...notice);
		});
		document.addEventListener('keyup', e => shell.camera_key_up(e.code));
		window.addEventListener('blur', () => shell.camera_blur());
		// look-controls: the mouse drags 0.002 rad per px; one finger 2π per screen width at half rate the other way; two
		// fingers pinch to move along the view
		const canvas = document.getElementById('view')!;
		canvas.addEventListener('mousedown', e => shell.camera_mouse_down(e.button, e.clientX, e.clientY));
		window.addEventListener('mousemove', e => shell.camera_mouse_move(e.clientX, e.clientY));
		window.addEventListener('mouseup', () => shell.camera_mouse_up());
		const points = (touches: TouchList) => Float64Array.from([...touches].flatMap(t => [t.pageX, t.pageY]));
		canvas.addEventListener('touchstart', e => shell.camera_touch_start(points(e.targetTouches)));
		window.addEventListener('touchmove', e => shell.camera_touch_move(points(e.touches), canvas.clientWidth, canvas.clientHeight));
		window.addEventListener('touchend', () => shell.camera_touch_end());
		this.refresh();
	}

	// the views' state after a step
	refresh() {
		const shell = this.#host.shell;
		const preview = shell.camera_preview();
		if (preview !== this.view.preview) this.#host.previewHint(preview);
		this.view.active = shell.camera_active();
		this.view.preview = preview;
		this.view.saved = this.#host.savedCamera();
	}

	#step(result: string): [string, string] | null {
		const notice = this.#host.run(result);
		this.refresh();
		return notice;
	}

	active(): boolean {
		return this.#host.shell.camera_active();
	}

	// The replays' first person is saved unless `keepValue`.
	setPov(on: boolean, keepValue: boolean) {
		this.#step(this.#host.shell.camera_set_pov(on, keepValue));
	}

	togglePov() {
		this.#step(this.#host.shell.camera_toggle_pov());
	}

	// A preview opens at the free camera where it is; back in a replay, the replays' first person applies again.
	setPreview(on: boolean) {
		this.#step(this.#host.shell.camera_set_preview(!!on));
	}

	// the Camera tab's mode buttons: first person or the free camera
	mode(pov: boolean) {
		if (this.active() !== pov) this.togglePov();
	}

	preset(which: CameraPreset) {
		this.#step(this.#host.shell.camera_preset(which));
	}

	// the free camera saved as the setting camera
	save() {
		this.#step(this.#host.shell.camera_save());
	}

	// the free camera back to the saved one
	restore() {
		this.#host.shell.camera_restore();
	}

	// The free camera at the stand-in player's head, looking down the track (for scripts).
	toHead() {
		this.#host.shell.camera_to_head();
	}

	// the recorded head pose as it is (an embedding page's raw camera)
	set rawHead(on: boolean) {
		this.#host.shell.camera_set_raw_head(on);
	}

	// the given parts of the free camera's pose
	setPose(pose: CameraPose) {
		const shell = this.#host.shell;
		const [x, y, z, pitch, yaw] = shell.camera_pose();
		shell.camera_set_pose(Float64Array.from([pose.px ?? x, pose.py ?? y, pose.pz ?? z, pose.rx ?? pitch, pose.ry ?? yaw]));
	}

	applyFpv() {
		this.#host.run(this.#host.shell.camera_fpv());
	}

	positionQuery(): string {
		return this.#host.shell.camera_query();
	}

	// Per frame before Player.frame.
	update(dt: number) {
		const pose = this.#host.shell.camera_update(dt);
		if (pose) this.#host.player.set_free_camera(pose[0], pose[1], pose[2], pose[3], pose[4], pose[5]);
	}

	// After a seek the first-person camera jumps instead of smoothing.
	snap() {
		this.#host.player.snap_camera();
	}
}
