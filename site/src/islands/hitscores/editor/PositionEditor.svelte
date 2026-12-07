<script lang="ts">
  import type { HsvVector } from "../../../app/hud/hsv-edit.ts";
  import type { EditSession } from "./session.svelte.ts";

  interface Props {
    session: EditSession;
  }

  // Where the hit scores go: as in the game, the game's end moved, or one fixed point; a side view of it.
  let { session }: Props = $props();

  type Mode = "fly" | "offset" | "fixed";
  type Axis = "x" | "y" | "z";
  const MODES: [Mode, string, string, string][] = [
    ["fly", "Fly away", "From the cut along its lane, as in the game", ""],
    [
      "offset",
      "Fly, end moved",
      "As in the game, the end point moved by the amounts below",
      "HSV targetPositionOffset",
    ],
    [
      "fixed",
      "Stay at one point",
      "Every hit score shows and stays at the point below",
      "HSV fixedPosition",
    ],
  ];
  const AXES: [Axis, string, [number, number]][] = [
    ["x", "Left / right (x)", [-4, 4]],
    ["y", "Down / up (y)", [-1, 5]],
    ["z", "Near / far (z)", [-2, 16]],
  ];

  const vec = (v: unknown): HsvVector | null =>
    Array.isArray(v)
      ? { x: v[0], y: v[1], z: v[2] }
      : v && typeof v === "object"
        ? (v as HsvVector)
        : null;

  const mode = $derived<Mode>(
    session.json.fixedPosition
      ? "fixed"
      : session.json.targetPositionOffset
        ? "offset"
        : "fly",
  );
  const key = $derived(
    mode === "fixed"
      ? "fixedPosition"
      : mode === "offset"
        ? "targetPositionOffset"
        : null,
  );
  const v = $derived(key ? vec(session.json[key]) : null);
  const num = (n: unknown) => Number(n || 0);

  // a side view (z to the right, y up): the player at z 0, a cut at (z 0.8, y 1.1), the game's end (z 7.55, y 0.15)
  const X = (z: number) => 22 + (z + 1) * 19;
  const Y = (y: number) => 112 - y * 28;
  const end = $derived(
    mode === "offset" && v
      ? { y: 0.15 + num(v.y), z: 7.55 + num(v.z) }
      : { y: 0.15, z: 7.55 },
  );

  function set(m: Mode) {
    const json = session.json;
    if (m === "fixed")
      json.fixedPosition = vec(json.fixedPosition) || { x: 0, y: 1.6, z: 4 };
    else delete json.fixedPosition;
    if (m === "offset")
      json.targetPositionOffset = vec(json.targetPositionOffset) || {
        x: 0,
        y: 0.5,
        z: 0,
      };
    else if (m === "fly") delete json.targetPositionOffset;
    session.commit();
  }

  function setAxis(axis: Axis, value: number) {
    if (!key) return;
    const point = vec(session.json[key])!;
    point[axis] = value;
    session.json[key] = point;
    session.commit();
  }
</script>

<div class="hsvSection">
  <h4>Where the hit scores go</h4>
  <div class="hsvModes">
    {#each MODES as [m, name, desc, title]}
      <button
        class={["hsvMode", mode === m && "selected"]}
        disabled={session.readOnly}
        {title}
        onclick={() => set(m)}
      >
        <span class="hsvModeName">{name}</span><span class="hsvModeDesc">
          {desc}
        </span>
      </button>
    {/each}
  </div>
  <div class="hsvDiagram">
    <svg
      viewBox="0 0 380 130"
      width="100%"
      height="130"
      role="img"
      aria-label="Side view of where the hit scores go"
    >
      <line x1="0" y1={Y(0)} x2="380" y2={Y(0)} stroke="#666" />
      <text x="4" y={Y(0) + 12} fill="#888" font-size="10">floor</text>
      <circle cx={X(0)} cy={Y(1.7)} r="6" fill="#bbb" />
      <line
        x1={X(0)}
        y1={Y(1.6)}
        x2={X(0)}
        y2={Y(0)}
        stroke="#bbb"
        stroke-width="2"
      />
      <text x={X(0) - 16} y={Y(1.7) - 10} fill="#aaa" font-size="10">
        player
      </text>
      <rect x={X(0.8) - 4} y={Y(1.1) - 4} width="8" height="8" fill="#e8317d" />
      <text x={X(0.8) + 7} y={Y(1.1) + 14} fill="#aaa" font-size="10">cut</text>
      {#if mode === "fixed" && v}
        <circle cx={X(num(v.z))} cy={Y(num(v.y))} r="6" fill="#ffd34d" />
        <text
          x={X(num(v.z)) + 9}
          y={Y(num(v.y)) - 6}
          fill="#ffd34d"
          font-size="10"
        >
          stays here
        </text>
      {:else}
        <path
          d={`M${X(0.8)} ${Y(1.1)} L${X(end.z)} ${Y(end.y)}`}
          stroke="#ffd34d"
          stroke-dasharray="4 3"
          fill="none"
        />
        <circle cx={X(end.z)} cy={Y(end.y)} r="5" fill="#ffd34d" />
        <text x={X(end.z) - 34} y={Y(end.y) - 9} fill="#ffd34d" font-size="10">
          ends here
        </text>
      {/if}
    </svg>
  </div>
  {#if key && v}
    {#each AXES as [axis, label, [min, max]]}
      <div class="row range">
        <span class="rowLabel">{label}</span><input
          type="range"
          class="settingRange"
          min={String(min)}
          max={String(max)}
          step="0.05"
          value={String(v[axis] || 0)}
          disabled={session.readOnly}
          oninput={(e) => setAxis(axis, Number(e.currentTarget.value))}
        /><output class="rowValue">{num(v[axis]).toFixed(2)}</output>
      </div>
    {/each}
    <p class="hint">
      {mode === "fixed"
        ? "In metres from the middle of the play area at the floor: y is the height, z how far ahead."
        : "In metres, added to where the game’s scores end."}
    </p>
  {/if}
</div>
