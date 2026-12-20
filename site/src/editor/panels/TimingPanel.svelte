<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import { SHIFT_NAMES } from "../state/timing.svelte.ts";
  import type { EditorState } from "../state/state.svelte.ts";

  let { state: s }: { state: EditorState } = $props();
  let tapped = $state<number | null>(null);

  const RATIOS: [number, string][] = [
    [2, "×2"],
    [0.5, "×½"],
    [1.5, "×3/2"],
    [2 / 3, "×2/3"],
  ];
  const ratio = (r: number) =>
    RATIOS.find(([v]) => Math.abs(v - r) < 0.01)?.[1] ?? `×${r.toFixed(2)}`;

  function phase(times: Float32Array, period: number) {
    let x = 0;
    let y = 0;
    for (const t of times) {
      const a = (2 * Math.PI * s.timeToBeat(t)) / period;
      x += Math.cos(a);
      y += Math.sin(a);
    }
    const n = Math.max(1, times.length);
    const at = ((Math.atan2(y, x) / (2 * Math.PI)) * period + period) % period;
    return { at, steady: Math.hypot(x, y) / n };
  }
  const beatPhase = $derived(
    s.song.analysis ? phase(s.song.analysis.beats, 1) : null,
  );
  const barPhase = $derived(
    s.song.analysis ? phase(s.song.analysis.downbeats, 4) : null,
  );
  const advice = $derived(s.timing.beatsAdvice);
  const adviceText = $derived(
    advice
      ? [
          advice.bpm !== s.timing.applied?.bpm &&
            `${advice.bpm.toFixed(2)} BPM`,
          advice.shift && `the grid moved ${SHIFT_NAMES[advice.shift]} beat`,
        ]
          .filter(Boolean)
          .join(" and ")
      : "",
  );
  const near = (v: number, period: number, step: number) =>
    Math.min(v % step, step - (v % step)) < 0.08 * period;

  function setBpm(bpm: number) {
    if (!s.info || !(bpm > 0)) return;
    s.setInfo({ ...s.info, bpm });
  }
</script>

<h2>Song tempo</h2>
<div class="ed-row">
  <label
    for="t-bpm"
    title="Beat 0 is the start of the audio file. Objects stay on their beats when the tempo changes: set it before mapping"
  >
    BPM
  </label>
  <input
    class="settingField"
    id="t-bpm"
    type="number"
    step="0.01"
    data-scrub-step="0.1"
    value={s.info?.bpm}
    onchange={(e) => setBpm(+(e.target as HTMLInputElement).value)}
  />
</div>
<h2>Detect from the song</h2>
<div class="ed-row">
  <button
    class="settingButton"
    disabled={!s.song.wave || s.busy}
    onclick={() => s.detectTiming()}
  >
    Detect the tempo
  </button>
  {#if !s.song.wave}<span class="ed-hint">
      waiting for the song to decode…
    </span>{/if}
</div>
{#if s.timing.guess}
  {@const g = s.timing.guess}
  <div class="box">
    <div
      class="ed-row"
      title={`${!s.song.soundChannels.length ? `${g.onsets.length} onsets show as ticks over the song view. ` : ""}Detected in ${(g.ms / 1000).toFixed(1)} s`}
    >
      <strong>{g.bpm.toFixed(2)} BPM</strong>
      <span class="ed-hint">
        first beat {g.firstBeat.toFixed(3)} s · {(g.confidence * 100).toFixed(
          0,
        )}% sure
      </span>
    </div>
    {#if g.confidence < 0.7}
      <p
        class="ed-hint warn"
        title="Guesses this unsure are right about half the time"
      >
        Unsure: check the other tempos, or tap along.
      </p>
    {/if}
    <div class="ed-row">
      <button
        class="settingButton primary"
        onclick={() => s.applyTiming(g.bpm, g.firstBeat)}
      >
        Use {g.bpm.toFixed(2)} BPM
      </button>
    </div>
    {#if g.alternatives.length}
      <div class="ed-row">
        <span class="ed-hint">Other tempos:</span>
        {#each g.alternatives.slice(0, 4) as [bpm] (bpm)}
          <button
            class="settingButton"
            onclick={() => s.applyTiming(bpm, g.firstBeat)}
            title="Use this tempo instead, with the same first beat"
          >
            {ratio(bpm / g.bpm)} · {+bpm.toFixed(2)}
          </button>
        {/each}
      </div>
    {/if}
    {#if !g.steady && g.regions.length > 1}
      <div class="ed-row">
        <button
          class="settingButton"
          onclick={() => s.applyTiming(g.bpm, g.firstBeat, g.regions)}
          title="The tempo seems to change. Detected changes are often misplaced: check each one under Tempo changes, or keep one tempo"
        >
          Use with {g.regions.length - 1} tempo changes (draft)
        </button>
      </div>
    {/if}
    {#if s.timing.applied}
      <div class="ed-row">
        <span class="ed-hint" title="When the grid is off by part of a beat">
          Move the grid:
        </span>
        <button class="settingButton" onclick={() => s.timing.shift(0.5)}>
          +½ beat
        </button>
        <button class="settingButton" onclick={() => s.timing.shift(0.25)}>
          +¼ beat
        </button>
        <button class="settingButton" onclick={() => s.timing.shift(-0.25)}>
          −¼ beat
        </button>
      </div>
    {/if}
  </div>
{/if}

{#if beatPhase && barPhase}
  <h2
    title="From the song's analysis (Beat This!): its beats and downbeats show as ticks under the sound rows"
  >
    The music's beats and bars
  </h2>
  <p class="ed-hint">
    {#if beatPhase.steady < 0.5}
      The analysis's beats drift across the grid: the tempo or the first beat
      may be off, or the music changes tempo.
    {:else if near(beatPhase.at, 1, 1)}
      The music's beats fall on the grid's beats.
    {:else}
      The music's beats fall {beatPhase.at.toFixed(2)} of a beat after the grid's
      beats.
    {/if}
    {#if beatPhase.steady >= 0.5 && barPhase.steady >= 0.5}
      {#if near(barPhase.at, 4, 4)}
        Its bars start with the grid's bars.
      {:else if near(barPhase.at, 4, 1)}
        Its bars start on beat {Math.round(barPhase.at) + 1} of the grid's bars.
      {/if}
    {/if}
  </p>
  {#if advice}
    <div class="ed-row">
      <span class="ed-hint">The beats suggest {adviceText}.</span>
      <button class="settingButton" onclick={() => s.timing.applyBeatsAdvice()}>
        Use it
      </button>
    </div>
  {/if}
{/if}

<h2>Tap the tempo</h2>
<div class="ed-row">
  <button
    class="settingButton"
    onclick={() => {
      s.timing.tap();
      tapped = s.timing.tapBpm;
    }}
  >
    Tap along with the beat
  </button>
  <span>{tapped ? `${tapped.toFixed(1)} BPM` : "tap at least 4 times"}</span>
  {#if tapped}<button
      class="settingButton"
      onclick={() => setBpm(Math.round(tapped! * 10) / 10)}
    >
      Use
    </button>{/if}
</div>

<h2>Tempo changes</h2>
{#if !s.lists.bpm.length}
  <p class="ed-hint">None: the whole song plays at {s.info?.bpm} BPM.</p>
{:else}
  <table class="box">
    <thead><tr><th>beat</th><th>BPM</th><th></th></tr></thead>
    <tbody>
      {#each s.lists.bpm as o (o.id)}
        <tr>
          <td>
            <input
              class="settingField"
              type="number"
              step="0.25"
              value={o.b}
              onchange={(e) =>
                s.update(
                  "bpm",
                  { ...o, b: +(e.target as HTMLInputElement).value },
                  "Move tempo change",
                )}
            />
          </td>
          <td>
            <input
              class="settingField"
              type="number"
              step="0.01"
              data-scrub-step="0.1"
              value={o.m}
              onchange={(e) =>
                s.update(
                  "bpm",
                  { ...o, m: +(e.target as HTMLInputElement).value },
                  "Change tempo",
                )}
            />
          </td>
          <td>
            <button
              class="settingButton iconButton"
              title="Delete"
              aria-label="Delete"
              onclick={() =>
                s.edit("Delete tempo change", (ed) => ed.remove("bpm", o.id), [
                  "bpm",
                ])}
            >
              <Icon name="trash-can" />
            </button>
          </td>
        </tr>
      {/each}
    </tbody>
  </table>
{/if}
<div class="ed-row">
  <button
    class="settingButton"
    onclick={() =>
      s.add(
        "bpm",
        { b: s.snapBeat(s.beat), m: +s.bpmAt(s.beat).toFixed(3) },
        "Add tempo change",
      )}
  >
    <Icon name="plus" /> Add at beat {+s.snapBeat(s.beat).toFixed(3)}
  </button>
</div>
