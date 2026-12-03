// Switches without a stop: a new replay of the same map (or a live stream's next map) is staged beside the load that
// plays; the song and view play on while it streams in and is set up, then it is swapped in on one frame.

// The staged replay's frames reach this far past the song time before the switch (s): the frames keep arriving faster
// than the song plays, and the player's LIGHT_LEAD (1.5 s) moves the light show onto the later ones in time.
export const SWAP_LEAD = 2;

// The player as a staged load `l` sees it. While `l.stage` is 'pending', each call runs inside Player.stage_focus,
// `swap_replay` stages the switch and a fresh load's `reset` stages its own map; a call while nothing is staged is
// dropped (it would land in the playing session). 'cancelled': nothing reaches the player; otherwise the player itself.
export function stagedPlayer(player, l) {
	return new Proxy(player, {
		get(target, key) {
			const v = Reflect.get(target, key);
			if (typeof v !== 'function') return v;
			return (...args) => {
				if (l.stage === 'cancelled') return undefined;
				if (l.stage !== 'pending') return v.apply(target, args);
				if (key === 'swap_replay') return target.stage_replay(...args);
				if (key === 'reset' && l.stageFresh) return target.stage_load(...args);
				if (!target.stage_focus(true)) return undefined;
				try {
					return v.apply(target, args);
				} finally {
					target.stage_focus(false);
				}
			};
		},
	});
}

// `status`: the staged replay's Player.replay_status. Every frame in also covers (a replay shorter than `t`).
export function framesCover(status, t) {
	if (!status) return false;
	if (status.framesComplete) return true;
	return typeof status.lastFrameTime === 'number' && status.lastFrameTime >= t + SWAP_LEAD;
}

// What a staged load waits for before its switch, null when it can be made now. A live switch needs no frames past the
// song's time (the next map starts from its own first frame): the live view says when it is due.
export function commitWait(l, status, t, objectsLoaded) {
	if (!l || l.stage !== 'pending') return 'not staged';
	if (!l.stagedSession) return 'setup';
	if (!l.envDone) return 'environment';
	if (!objectsLoaded) return 'objects';
	if (l.live) return l.live.due && l.live.due() ? null : 'due';
	if (!framesCover(status, t)) return 'frames';
	return null;
}
