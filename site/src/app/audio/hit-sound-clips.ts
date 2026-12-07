// The hit sounds' clips: the sound choices' files, the game's clips file and the cut sounds' volume envelopes.

// NoteCutSoundEffectManager._audioSamplesBeatAlignOffset: the hit of the game's clips (and of custom sounds made for
// the game)
export const HIT = 0.185;
// hit: the clip's attack (the first sample within -20 dB of the peak, s); db: the gain giving the Click's loudness as browsers play it
export const SOUNDS: Record<string, { url: string; hit: number; db: number }> =
  {
    click: { url: "assets/sounds/defaulthitsound.ogg", hit: 0.17993, db: 0 },
    "attack-snap": {
      url: "assets/sounds/attack-snap.ogg",
      hit: 0.18002,
      db: 12.14,
    },
    "ios-keyboard-click": {
      url: "assets/sounds/ios-keyboard-click.ogg",
      hit: 0.18125,
      db: 9.59,
    },
    "phonk-cowbell": {
      url: "assets/sounds/phonk-cowbell.ogg",
      hit: 0.00009,
      db: 7.49,
    },
    "quiet-hihat": {
      url: "assets/sounds/quiet-hihat.ogg",
      hit: 0.18043,
      db: 15.59,
    },
    tick: { url: "assets/sounds/tick.ogg", hit: 0.18007, db: 34.84 },
    "tongue-click": {
      url: "assets/sounds/tongue-click.ogg",
      hit: 0.17921,
      db: 9.41,
    },
  };

interface Clip {
  name: string;
  buffer: AudioBuffer;
}

export type GameClips = Record<"long" | "short" | "bad", Clip[]>;

export interface Envelope {
  t: Float32Array;
  v: Float32Array;
}

export function base64ToBytes(text: string): Uint8Array {
  const s = atob(text);
  const out = new Uint8Array(s.length);
  for (let i = 0; i < s.length; i++) out[i] = s.charCodeAt(i);
  return out;
}

export function bytesToBase64(bytes: Uint8Array): string {
  let s = "";
  for (let i = 0; i < bytes.length; i += 0x8000)
    s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(s);
}

export function stopNodes(nodes: AudioNode[]) {
  for (const node of nodes) {
    try {
      (node as AudioScheduledSourceNode).stop?.();
    } catch (e) {}
    node.disconnect();
  }
}

// gameclips.bssfx.gz: the BSSFX1 magic and two zero bytes, a u32 header length, the JSON header, the int16 samples
export function parseClips(
  context: BaseAudioContext,
  bytes: Uint8Array,
): GameClips {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const magic = String.fromCharCode(...bytes.subarray(0, 6));
  if (magic !== "BSSFX1") throw new Error("not a game clips file");
  const n = view.getUint32(8, true);
  const header: {
    rate: number;
    clips: {
      name: string;
      set: keyof GameClips;
      samples: number;
      offset: number;
    }[];
  } = JSON.parse(new TextDecoder().decode(bytes.subarray(12, 12 + n)));
  const base = 12 + n;
  const sets: GameClips = { long: [], short: [], bad: [] };
  for (const c of header.clips) {
    const buffer = context.createBuffer(1, c.samples, header.rate);
    const ch = buffer.getChannelData(0);
    for (let k = 0; k < c.samples; k++)
      ch[k] = view.getInt16(base + c.offset + 2 * k, true) / 32768;
    sets[c.set].push({ name: c.name, buffer });
  }
  return sets;
}

export function readEnvelopes(e: Float32Array, n: number): (Envelope | null)[] {
  const envelopes: (Envelope | null)[] = new Array(n).fill(null);
  let at = 0;
  for (let i = 0; i < n && at < e.length; i++) {
    const m = e[at++];
    if (m > 0) {
      const env = { t: new Float32Array(m), v: new Float32Array(m) };
      for (let k = 0; k < m; k++) {
        env.t[k] = e[at + 2 * k];
        env.v[k] = e[at + 2 * k + 1];
      }
      envelopes[i] = env;
    }
    at += 2 * m;
  }
  return envelopes;
}
