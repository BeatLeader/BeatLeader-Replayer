// The free camera (A-Frame look-controls / wasd-controls behaviour) and the first-person switch.
// The free camera is kept in three.js space (saved cameras and the cpx.. URL params stay interchangeable with the JS
// player's) and handed to the engine in Unity space: position (x, y, -z), yaw and pitch negated.
//   ?forceFpv=true   start in first person
//   ?rawHead=1       the recorded head pose as it is: no offset, smoothing or fov change (comparisons)

const PI_2 = Math.PI / 2;
// A-Frame wasd-controls: fly, max delta 0.2 s
const ACCELERATION = 65;
const EASING = 20;
const KEYS = ['KeyW', 'KeyA', 'KeyS', 'KeyD', 'KeyX', 'KeyC'];
const FOV = 80;

export class Cameras {
	constructor(player, settings, notify) {
		this.player = player;
		this.settings = settings;
		this.notify = notify;
		this.position = [0, 1.75, 2];
		this.pitch = 0;
		this.yaw = 0;
		this.velocity = [0, 0, 0];
		this.zoom = 0;
		this.keys = new Set();
		// the replays' first person (saved as fpvCameraIsOn)
		this.pov = false;
		this.preview = false;
		// A map preview's own "Player" camera, never saved: a preview has no recorded head, so it never inherits the
		// replays' first person and opens at the free camera.
		this.previewPov = false;
		this.drag = null;
		const params = new URLSearchParams(location.search);
		this.rawHead = params.get('rawHead') === '1';
		this.restoreButton = document.getElementById('cameraRestore');
		this.saveButton = document.getElementById('cameraSave');

		document.querySelectorAll('.povswitch').forEach(el =>
			el.addEventListener('click', e => {
				e.preventDefault();
				this.togglePov();
			})
		);
		document.querySelectorAll('#cameraMode button').forEach(el => el.addEventListener('click', () => this.active() !== (el.dataset.mode === 'pov') && this.togglePov()));
		document.getElementById('cameraToLeft').addEventListener('click', () => this.preset('left'));
		document.getElementById('cameraToCenter').addEventListener('click', () => this.preset('center'));
		document.getElementById('cameraToRight').addEventListener('click', () => this.preset('right'));
		this.restoreButton.addEventListener('click', () => this.restoreFromSettings());
		this.saveButton.addEventListener('click', () => {
			this.settings.set('camera', {px: this.position[0], py: this.position[1], pz: this.position[2], rx: this.pitch, ry: this.yaw});
			this.restoreButton.disabled = false;
		});

		document.addEventListener('keydown', e => {
			if (e.keyCode === 70 && e.shiftKey) {
				this.togglePov();
				this.notify(this.active() ? (this.preview ? 'Player Camera' : 'POV Camera') : 'Free Camera', 'video');
			} else if (e.keyCode === 81 && e.shiftKey) {
				this.preset('left');
				this.notify('Camera: Left View', 'arrow-left');
			} else if (e.keyCode === 82 && e.shiftKey) {
				this.preset('center');
				this.notify('Camera: Center View', 'arrow-up');
			} else if (e.keyCode === 69 && e.shiftKey) {
				this.preset('right');
				this.notify('Camera: Right View', 'arrow-right');
			}
			// movement keys only while nothing else has the focus
			if (!e.metaKey && document.activeElement === document.body && KEYS.includes(e.code)) this.keys.add(e.code);
		});
		document.addEventListener('keyup', e => this.keys.delete(e.code));
		window.addEventListener('blur', () => this.keys.clear());

		// look-controls: the mouse drags 0.002 rad per px; one finger 2π per screen width at half rate the other way;
		// two fingers pinch to move along the view
		const canvas = document.getElementById('view');
		canvas.addEventListener('mousedown', e => {
			if (e.button !== 0) return;
			this.drag = {x: e.clientX, y: e.clientY};
		});
		window.addEventListener('mousemove', e => {
			if (!this.drag) return;
			const dx = e.clientX - this.drag.x;
			const dy = e.clientY - this.drag.y;
			this.drag = {x: e.clientX, y: e.clientY};
			this.yaw -= dx * 0.002;
			this.pitch = Math.max(-PI_2, Math.min(PI_2, this.pitch - dy * 0.002));
		});
		window.addEventListener('mouseup', () => (this.drag = null));
		let touches = null;
		canvas.addEventListener('touchstart', e => {
			const t = [...e.targetTouches];
			touches = t.length >= 2 ? {pinch: dist(t[0], t[1]), point: null} : {pinch: null, point: [t[0].pageX, t[0].pageY]};
		});
		window.addEventListener('touchmove', e => {
			if (!touches) return;
			const t = [...e.touches];
			if (touches.pinch !== null && t.length >= 2) {
				this.zoom = -1 * (1 - dist(t[0], t[1]) / touches.pinch);
			} else if (touches.point && t.length) {
				const dX = (2 * Math.PI * (t[0].pageX - touches.point[0])) / canvas.clientWidth;
				const dY = (2 * Math.PI * (t[0].pageY - touches.point[1])) / canvas.clientHeight;
				this.yaw += dX * 0.5;
				this.pitch = Math.max(-PI_2, Math.min(PI_2, this.pitch + dY * 0.5));
				touches.point = [t[0].pageX, t[0].pageY];
			}
		});
		window.addEventListener('touchend', () => {
			touches = null;
			this.zoom = 0;
		});

		settings.onChange((s, key) => {
			if (key === null || /^(camera|fov$|force)/.test(key)) this.applyFpv();
			if (key === 'fpvCameraIsOn') this.setPov(!!s.fpvCameraIsOn, true);
			if (key === 'camera' && s.camera) this.restoreFromSettings();
		});

		let pov = false;
		if (params.get('forceFpv') || this.rawHead) {
			pov = true;
		} else if (settings.get('saveFpvToggle')) {
			pov = !!settings.get('fpvCameraIsOn');
		} else if (settings.get('fpvCameraIsOn')) {
			settings.set('fpvCameraIsOn', false);
		}
		this.setPov(pov, true);
		const q = ['cpx', 'cpy', 'cpz', 'crx', 'cry'].map(k => params.get(k));
		if (q.some(v => v !== null && v.length)) {
			const [px, py, pz, rx, ry] = q.map(v => parseFloat(v) || 0);
			this.position = [px, py, pz];
			this.pitch = rx;
			this.yaw = ry;
		} else if (settings.get('savedCameraDefault') && settings.get('camera')) {
			this.restoreFromSettings();
		}
		this.applyFpv();
		this.updateSaveButtons();
	}

	// "Force look upright" levels the camera by the replay's mean head pitch / roll; in that mode cameraUprightTilt
	// (about the levelled camera's X axis) replaces the X rotation offset, each mode keeping its own value.
	applyFpv() {
		const s = this.settings;
		const upright = !!s.get('forceForwardLookDirection');
		this.player.set_fpv(s.num('cameraZPosition'), s.num('cameraXRotation'), s.num('cameraPositionSmoothing'), s.num('cameraRotationSmoothing'), upright, s.num('fov'), s.num('cameraUprightTilt') || 0);
		document.querySelectorAll('.uprightOff').forEach(el => (el.hidden = upright));
		document.querySelectorAll('.uprightOn').forEach(el => (el.hidden = !upright));
	}

	active() {
		return this.preview ? this.previewPov : this.pov;
	}

	// The replays' first person is saved unless `keepValue`.
	setPov(on, keepValue) {
		if (this.preview) this.previewPov = on;
		else {
			this.pov = on;
			if (!keepValue) this.settings.set('fpvCameraIsOn', on);
		}
		// A preview's player camera is the stand-in head (FirstPersonFlyingController's (0, 1.7, 0), moved by a Noodle
		// player track, no offsets or smoothing) at the free camera's fov, which this free camera pose sets.
		if (on && this.preview && !this.rawHead) this.player.set_free_camera(0, 1.7, 0, 0, 0, FOV);
		this.player.set_camera_mode(on ? (this.rawHead || this.preview ? 2 : 1) : 0);
		document.querySelectorAll('.povswitch').forEach(el => el.classList.toggle('active', on));
		document.querySelectorAll('#cameraMode button').forEach(el => el.classList.toggle('active', (el.dataset.mode === 'pov') === on));
		this.updateSaveButtons();
	}

	togglePov() {
		this.setPov(!this.active(), false);
	}

	// A preview opens at the free camera where it is; back in a replay, the replays' first person applies again.
	setPreview(on) {
		on = !!on;
		if (on === this.preview) return;
		this.preview = on;
		this.previewPov = on && this.rawHead;
		const pov = document.querySelector('#cameraMode button[data-mode="pov"]');
		if (pov) {
			pov.textContent = on ? 'Player' : 'First person';
			pov.title = on ? "The player's eyes: the stand-in player's head (0, 1.7 m) looking down the track (shift+f)" : 'First person view (shift+f)';
		}
		const hint = document.getElementById('cameraPreviewHint');
		if (hint) hint.hidden = !on;
		this.setPov(this.active(), true);
	}

	preset(which) {
		const p = {left: [-2, 1.75, 0, -PI_2], center: [0, 1.75, 2, 0], right: [2, 1.75, 0, PI_2]}[which];
		this.position = [p[0], p[1], p[2]];
		this.pitch = 0;
		this.yaw = p[3];
		this.velocity = [0, 0, 0];
		if (this.active()) this.setPov(false, false);
	}

	// The free camera at the stand-in player's head, looking down the track (for scripts).
	toHead() {
		this.position = [0, 1.7, 0];
		this.pitch = 0;
		this.yaw = 0;
		this.velocity = [0, 0, 0];
	}

	restoreFromSettings() {
		const c = this.settings.get('camera');
		if (!c) return;
		this.position = [c.px, c.py, c.pz];
		this.pitch = c.rx;
		this.yaw = c.ry;
	}

	updateSaveButtons() {
		this.restoreButton.disabled = this.active() || !this.settings.get('camera');
		this.saveButton.disabled = this.active();
	}

	positionQuery() {
		const p = this.position;
		return `cpx=${p[0].toFixed(3)}&cpy=${p[1].toFixed(3)}&cpz=${p[2].toFixed(3)}&crx=${this.pitch.toFixed(3)}&cry=${this.yaw.toFixed(3)}`;
	}

	// Per frame before Player.frame.
	update(dt) {
		const v = this.velocity;
		if (dt > 0.2) {
			v.fill(0);
		} else {
			for (let i = 0; i < 3; i++) {
				if (v[i] !== 0) v[i] -= v[i] * EASING * dt;
				if (Math.abs(v[i]) < 0.00001) v[i] = 0;
			}
			const k = this.keys;
			if (k.has('KeyA')) v[0] -= ACCELERATION * dt;
			if (k.has('KeyD')) v[0] += ACCELERATION * dt;
			if (k.has('KeyW')) v[2] -= ACCELERATION * dt;
			if (k.has('KeyS')) v[2] += ACCELERATION * dt;
			if (k.has('KeyX')) v[1] -= ACCELERATION * dt;
			if (k.has('KeyC')) v[1] += ACCELERATION * dt;
			if (this.zoom) v[2] -= this.zoom * ACCELERATION * dt;
		}
		if (v[0] || v[1] || v[2]) {
			// velocity · dt rotated by Euler(pitch, yaw, 0, 'YXZ') (fly: pitch included)
			const [x, y, z] = [v[0] * dt, v[1] * dt, v[2] * dt];
			const cp = Math.cos(this.pitch);
			const sp = Math.sin(this.pitch);
			const y1 = y * cp - z * sp;
			const z1 = y * sp + z * cp;
			const cy = Math.cos(this.yaw);
			const sy = Math.sin(this.yaw);
			this.position[0] += x * cy + z1 * sy;
			this.position[1] += y1;
			this.position[2] += -x * sy + z1 * cy;
		}
		if (!this.active()) {
			const p = this.position;
			this.player.set_free_camera(p[0], p[1], -p[2], (-this.yaw * 180) / Math.PI, (-this.pitch * 180) / Math.PI, FOV);
		}
	}

	// After a seek the first-person camera jumps instead of smoothing.
	snap() {
		this.player.snap_camera();
	}
}

function dist(a, b) {
	return Math.hypot(a.pageX - b.pageX, a.pageY - b.pageY);
}
