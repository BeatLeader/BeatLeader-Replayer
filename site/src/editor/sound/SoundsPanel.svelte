<script lang="ts">
  import type { EditorState } from "../state/state.svelte.ts";
  import type { Obj } from "../state/model.ts";
  import type { Channel, ChannelId } from "../analysis/types.ts";
  import {
    follows,
    LINK_WINDOW,
    lowerBound,
    SOUND_COLORS,
    STRONG,
  } from "./sounds.ts";

  let { state: s }: { state: EditorState } = $props();

  const scope = $derived.by(() => {
    const chosen = s
      .selected()
      .filter((x) => x.kind === "note")
      .map((x) => x.obj);
    if (chosen.length >= 8) {
      const beats = chosen.map((o) => o.b);
      return {
        label: `the selected notes' span`,
        subject: `The ${chosen.length} selected notes`,
        notes: chosen,
        b0: Math.min(...beats),
        b1: Math.max(...beats) + 1e-3,
      };
    }
    const bar = Math.floor(s.beat / 4) * 4;
    const b0 = Math.max(0, bar - 16);
    const b1 = bar + 16;
    return {
      label: `beats ${b0}–${b1}`,
      subject: `Notes in beats ${b0}–${b1}`,
      notes: s.lists.note.filter((o: Obj) => o.b >= b0 && o.b < b1),
      b0,
      b1,
    };
  });
  const noteTimes = $derived(
    scope.notes.map((o) => s.beatToTime(o.b)).sort((a, b) => a - b),
  );
  const followed = $derived(
    follows(noteTimes, s.song.linkChannels).slice(0, 3),
  );

  const nameOf = (id: ChannelId) =>
    s.song.analysis?.channels.find((c) => c.id === id)?.label ?? id;

  const single = $derived.by(() => {
    const chosen = s.selected();
    if (chosen.length !== 1 || chosen[0].kind !== "note") return null;
    return { link: s.song.noteSound(chosen[0].obj.b) };
  });

  function stats(channel: Channel) {
    const t0 = s.beatToTime(scope.b0);
    const t1 = s.beatToTime(scope.b1);
    const { times, strengths } = channel;
    let hits = 0;
    let covered = 0;
    for (
      let i = lowerBound(times, t0);
      i < times.length && times[i] < t1;
      i++
    ) {
      if (strengths[i] < STRONG) continue;
      hits++;
      const j = lowerBound(noteTimes, times[i] - LINK_WINDOW);
      if (j < noteTimes.length && noteTimes[j] <= times[i] + LINK_WINDOW)
        covered++;
    }
    return { hits, covered };
  }

  function toggle(id: ChannelId) {
    s.sounds = s.sounds.includes(id)
      ? s.sounds.filter((x) => x !== id)
      : [...s.sounds, id];
  }

  function step(id: ChannelId, dir: 1 | -1) {
    s.song.soundFocus = id;
    if (!s.song.seekSound(dir))
      s.status = `No ${dir > 0 ? "later" : "earlier"} ${nameOf(id)} hit.`;
  }

  const lateness = (offset: number) => {
    const ms = Math.round(offset * 1000);
    return Math.abs(ms) < 5
      ? ""
      : `, ${Math.abs(ms)} ms ${ms > 0 ? "after" : "before"} it`;
  };
</script>

<h2
  title={s.song.analysis
    ? Object.entries(s.song.analysis.models)
        .map(([k, v]) => `${k}: ${v.split(" (")[0]}`)
        .join(" · ")
    : undefined}
>
  Sounds
</h2>
{#if s.song.analysisProgress}
  <p class="ed-hint">
    {s.song.analysisProgress.stage}… {Math.round(
      s.song.analysisProgress.done * 100,
    )}%
    <button class="settingButton" onclick={() => s.song.cancelAnalysis()}>
      Cancel
    </button>
  </p>
{:else if !s.song.analysis}
  <div class="ed-row">
    <button
      class="settingButton"
      disabled={!s.song.wave}
      onclick={() => s.song.analyze()}
      title="Drums, bass, vocals and the rest separated (Demucs), each drum's hits (ADTOF) and the beats (Beat This!). It runs in this browser; the models (about 200 MB) download once"
    >
      Analyze the song
    </button>
    <span class="ed-hint">Shows which sound each note sits on.</span>
  </div>
{:else}
  <ul class="sounds">
    {#each s.song.analysis.channels as channel (channel.id)}
      {@const shown = s.sounds.includes(channel.id)}
      {@const counts = shown ? stats(channel) : null}
      <li
        class:child={!!channel.parent}
        class:focus={s.song.soundFocus === channel.id}
      >
        <label>
          <span class="switch">
            <input
              type="checkbox"
              checked={shown}
              onchange={() => toggle(channel.id)}
            /><span class="slider"></span>
          </span>
          <span class="swatch" style:background={SOUND_COLORS[channel.id]}
          ></span>
          {channel.label}
        </label>
        {#if counts}
          <span
            class="count"
            title="{channel.label} hits in {scope.label} with a note within {LINK_WINDOW *
              1000} ms"
          >
            {counts.covered}/{counts.hits} with notes
          </span>
          <button
            class="settingButton"
            title="Previous {channel.label} hit (,)"
            onclick={() => step(channel.id, -1)}
          >
            ‹
          </button>
          <button
            class="settingButton"
            title="Next {channel.label} hit (.)"
            onclick={() => step(channel.id, 1)}
          >
            ›
          </button>
          <button
            class="settingButton"
            title="Select the notes on {channel.label} hits: among the selected notes when two or more are selected, else in the whole map"
            onclick={() => s.song.selectOnSound(channel.id)}
          >
            Select
          </button>
        {/if}
      </li>
    {/each}
  </ul>
  <p class="ed-hint">
    {#if scope.notes.length < 8}
      Too few notes in {scope.label} to tell which sound they follow.
    {:else if followed.length}
      {scope.subject} follow
      {#each followed as f, i (f.channel)}
        {i ? ", " : ""}<span
          title="{f.hits} of {scope.notes.length} notes sit on a {nameOf(
            f.channel,
          )} hit; {Math.round(
            f.lift * 100,
          )}% beyond what chance gives this channel"
          style:color={SOUND_COLORS[f.channel]}
        >
          {nameOf(f.channel)}
          {Math.round(f.lift * 100)}%{lateness(f.offset)}
        </span>
      {/each}.
    {:else}
      {scope.subject} follow no single shown sound.
    {/if}
  </p>
  {#if single}
    <p class="ed-hint">
      {#if single.link}
        The selected note sits on a
        <span style:color={SOUND_COLORS[single.link.channel]}>
          {nameOf(single.link.channel)}
        </span>
        hit{Math.round(single.link.dt * 1000)
          ? `, ${Math.abs(Math.round(single.link.dt * 1000))} ms ${single.link.dt > 0 ? "after" : "before"} it`
          : ""}.
      {:else}
        The selected note has no shown sound within {LINK_WINDOW * 1000} ms.
      {/if}
    </p>
  {/if}
{/if}
