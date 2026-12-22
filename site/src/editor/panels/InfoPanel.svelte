<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import Icon from "#lib/Icon.svelte";
  import type { EditorState } from "../state/state.svelte.ts";
  import type { DifficultyDoc, InfoDoc, SaveFormat } from "../state/model.ts";
  import { ENVIRONMENTS } from "../state/environments.ts";
  import {
    characteristicName,
    difficultyLabel,
    environmentTitle,
  } from "../labels.ts";
  import ColorSchemesDialog from "./ColorSchemesDialog.svelte";

  let { state: s }: { state: EditorState } = $props();

  const CHARACTERISTICS = [
    "Standard",
    "OneSaber",
    "NoArrows",
    "360Degree",
    "90Degree",
    "Legacy",
    "Lawless",
    "Lightshow",
  ];
  const DIFFICULTIES = ["Easy", "Normal", "Hard", "Expert", "ExpertPlus"];
  const DEFAULT_NJS: Record<string, number> = {
    Easy: 10,
    Normal: 10,
    Hard: 12,
    Expert: 16,
    ExpertPlus: 18,
  };

  let newChar = $state("Standard");
  let newDiff = $state("Expert");
  let copy = $state(true);
  let schemesOpen = $state(false);
  let confirmDelete = $state<string | null>(null);

  // Preview playback
  let previewPlaying = $state(false);
  let previewCtx: AudioContext | null = null;
  let previewSrc: AudioBufferSourceNode | null = null;

  function stopPreview() {
    try {
      previewSrc?.stop();
    } catch {}
    previewSrc = null;
    if (previewCtx) {
      void previewCtx.close();
      previewCtx = null;
    }
    previewPlaying = false;
  }

  function togglePreview() {
    if (previewPlaying) {
      stopPreview();
      return;
    }
    const wave = s.song.wave;
    const info = s.info;
    if (!wave || !info) return;
    if (s.playing) s.pause();
    const ctx = new AudioContext();
    const buf = ctx.createBuffer(1, wave.samples.length, wave.sampleRate);
    buf.getChannelData(0).set(wave.samples);
    const src = ctx.createBufferSource();
    src.buffer = buf;
    const gain = ctx.createGain();
    const start = Math.max(0, Math.min(wave.duration, info.previewStartTime));
    const dur = Math.max(0.1, Math.min(wave.duration - start, info.previewDuration));
    const now = ctx.currentTime;
    const fade = Math.min(0.15, dur * 0.25);
    const chromeUi = s.preview.api.chromeUi();
    const rawVol = chromeUi
      ? chromeUi.volume.master * chromeUi.volume.music
      : 0.35;
    const peakGain = Math.max(0.0001, Math.min(1, rawVol * rawVol));
    gain.gain.setValueAtTime(0.0001, now);
    gain.gain.linearRampToValueAtTime(peakGain, now + fade);
    gain.gain.setValueAtTime(peakGain, now + Math.max(fade, dur - fade));
    gain.gain.linearRampToValueAtTime(0.0001, now + dur);
    src.connect(gain);
    gain.connect(ctx.destination);
    src.onended = () => {
      if (previewSrc === src) stopPreview();
    };
    previewCtx = ctx;
    previewSrc = src;
    previewPlaying = true;
    src.start(now, start, dur);
  }

  onDestroy(stopPreview);

  function patch(change: (info: InfoDoc) => void) {
    if (!s.info) return;
    const info: InfoDoc = JSON.parse(JSON.stringify(s.info));
    change(info);
    s.setInfo(info);
  }

  const envNames = Object.keys(ENVIRONMENTS).sort((a, b) =>
    environmentTitle(a).localeCompare(environmentTitle(b)),
  );
  const splitNames = (text: string) =>
    text
      .split(",")
      .map((n) => n.trim())
      .filter(Boolean);

  // Beat Saber jump math (matches bsr-game/src/level/movement.rs)
  const START_HALF_JUMP_BEATS = 4;
  const MAX_HALF_JUMP_DISTANCE = 18;

  function effectiveNjs(d: DifficultyDoc): number {
    return d.njs > 0 ? d.njs : (DEFAULT_NJS[d.difficulty] ?? 16);
  }

  function baseHalfBeats(bpm: number, njs: number): number {
    const oneBeat = 60 / Math.max(1, bpm);
    let half = START_HALF_JUMP_BEATS;
    while (njs * oneBeat * half > MAX_HALF_JUMP_DISTANCE - 0.001) {
      half /= 2;
    }
    return half;
  }

  function jumpStats(bpm: number, d: DifficultyDoc) {
    const safeBpm = Math.max(1, bpm);
    const oneBeat = 60 / safeBpm;
    const njs = effectiveNjs(d);
    const base = baseHalfBeats(safeBpm, njs);
    const hjd = Math.max(0.25, base + d.offset);
    const rtMs = hjd * oneBeat * 1000;
    const jd = njs * hjd * oneBeat * 2;
    return { njs, oneBeat, base, hjd, rtMs, jd };
  }

  const round2 = (n: number) => Math.round(n * 100) / 100;
  const round3 = (n: number) => Math.round(n * 1000) / 1000;

  function setHjd(si: number, di: number, targetHjd: number) {
    if (!Number.isFinite(targetHjd)) return;
    patch((i) => {
      const d = i.sets[si].difficulties[di];
      const base = baseHalfBeats(i.bpm, effectiveNjs(d));
      d.offset = round3(Math.max(0.25, targetHjd) - base);
    });
  }

  function setRt(si: number, di: number, targetRtMs: number) {
    if (!Number.isFinite(targetRtMs)) return;
    patch((i) => {
      const d = i.sets[si].difficulties[di];
      const oneBeat = 60 / Math.max(1, i.bpm);
      const targetHjd = Math.max(0.25, targetRtMs / 1000 / oneBeat);
      const base = baseHalfBeats(i.bpm, effectiveNjs(d));
      d.offset = round3(targetHjd - base);
    });
  }

  function setJd(si: number, di: number, targetJd: number) {
    if (!Number.isFinite(targetJd) || targetJd <= 0) return;
    patch((i) => {
      const d = i.sets[si].difficulties[di];
      const oneBeat = 60 / Math.max(1, i.bpm);
      const njs = effectiveNjs(d);
      const targetHjd = Math.max(0.25, targetJd / (2 * njs * oneBeat));
      const base = baseHalfBeats(i.bpm, njs);
      d.offset = round3(targetHjd - base);
    });
  }

  // Custom difficulty label (SongCore: _difficultyLabel in v2/v3, difficultyLabel in v4)
  function customLabelOf(d: DifficultyDoc): string {
    const cd = d.customData as Record<string, unknown> | undefined;
    if (!cd || typeof cd !== "object") return "";
    const v = cd._difficultyLabel ?? cd.difficultyLabel;
    return typeof v === "string" ? v : "";
  }

  function setCustomLabel(si: number, di: number, value: string) {
    const trimmed = value.trim();
    patch((i) => {
      const d = i.sets[si].difficulties[di];
      const cd =
        d.customData && typeof d.customData === "object"
          ? { ...(d.customData as Record<string, unknown>) }
          : {};
      delete cd._difficultyLabel;
      delete cd.difficultyLabel;
      if (trimmed) {
        cd[s.format === "v4" ? "difficultyLabel" : "_difficultyLabel"] =
          trimmed;
      }
      d.customData = Object.keys(cd).length ? cd : undefined;
    });
  }

  // Per-difficulty environment helpers
  function envForDiff(info: InfoDoc, characteristic: string, d: DifficultyDoc): string {
    if (d.environment !== undefined && info.environmentNames[d.environment]) {
      return info.environmentNames[d.environment];
    }
    if (characteristic === "360Degree" || characteristic === "90Degree") {
      return info.allDirectionsEnvironmentName || info.environmentName;
    }
    return info.environmentName;
  }

  function setDiffEnv(si: number, di: number, envName: string) {
    patch((i) => {
      const d = i.sets[si].difficulties[di];
      if (!envName) {
        delete d.environment;
        return;
      }
      let idx = i.environmentNames.indexOf(envName);
      if (idx < 0) {
        i.environmentNames.push(envName);
        idx = i.environmentNames.length - 1;
      }
      d.environment = idx;
    });
  }

  const totalDiffs = $derived(
    s.info?.sets.reduce((acc, set) => acc + set.difficulties.length, 0) ?? 0,
  );

  let picker: HTMLInputElement | undefined = $state();
  let coverUrl: string | null = $state(null);
  let coverSize = $state<{ w: number; h: number } | null>(null);
  $effect(() => {
    void s.coverRevision;
    let live = true;
    let url: string | null = null;
    coverSize = null;
    untrack(() => s.coverBlob())
      .catch(() => null)
      .then((blob) => {
        if (!live) return;
        url = blob && URL.createObjectURL(blob);
        coverUrl = url;
      });
    return () => {
      live = false;
      if (url) URL.revokeObjectURL(url);
    };
  });
</script>

{#if s.info}
  {@const info = s.info}
  <div class="infoContainer">
    <div class="infoTopGrid">
      <section class="infoCard">
        <h2>Song</h2>
        <div class="infoCoverBlock">
          <span class="infoCoverHeading">Cover</span>
          <div class="infoCoverRow">
            {#if coverUrl}
              <img
                class="infoCoverImg"
                src={coverUrl}
                alt=""
                onload={(e) => {
                  const img = e.currentTarget as HTMLImageElement;
                  coverSize = {
                    w: img.naturalWidth,
                    h: img.naturalHeight,
                  };
                }}
              />
            {:else}
              <span class="infoCoverImg infoCoverEmpty"></span>
            {/if}
            <div class="infoCoverSide">
              <div class="infoCoverActions">
                <button
                  type="button"
                  class="settingButton"
                  onclick={() => picker?.click()}
                >
                  Choose image…
                </button>
                {#if info.coverImageFilename}
                  <button
                    type="button"
                    class="settingButton"
                    onclick={() => s.removeCover()}
                  >
                    Remove
                  </button>
                {/if}
              </div>
              {#if coverUrl && coverSize}
                <span class="infoHint">{coverSize.w}×{coverSize.h} px</span>
              {:else if !coverUrl}
                <span class="infoHint">Square JPG or PNG, 256×256+</span>
              {/if}
            </div>
            <input
              bind:this={picker}
              type="file"
              accept="image/*"
              hidden
              onchange={(e) => {
                const input = e.currentTarget as HTMLInputElement;
                const file = input.files?.[0];
                input.value = "";
                if (file) void s.pickCover(file);
              }}
            />
          </div>
        </div>
        <div class="infoFields">
          <label class="infoField">
            <span>Song name</span>
            <input
              class="settingField"
              value={info.songName}
              onchange={(e) =>
                patch(
                  (i) => (i.songName = (e.currentTarget as HTMLInputElement).value),
                )}
            />
          </label>
          <label class="infoField">
            <span>Subtitle</span>
            <input
              class="settingField"
              value={info.songSubName}
              onchange={(e) =>
                patch(
                  (i) =>
                    (i.songSubName = (e.currentTarget as HTMLInputElement).value),
                )}
            />
          </label>
          <label class="infoField">
            <span>Artist</span>
            <input
              class="settingField"
              value={info.songAuthorName}
              onchange={(e) =>
                patch(
                  (i) =>
                    (i.songAuthorName = (e.currentTarget as HTMLInputElement).value),
                )}
            />
          </label>
          {#if s.format !== "v4"}
            <label class="infoField">
              <span>Mapper(s)</span>
              <input
                class="settingField"
                value={info.levelAuthorName}
                onchange={(e) =>
                  patch(
                    (i) =>
                      (i.levelAuthorName = (
                        e.currentTarget as HTMLInputElement
                      ).value),
                  )}
              />
            </label>
          {/if}
          <div class="infoField">
            <span>Preview start time</span>
            <div class="infoPreviewRow">
              <input
                class="settingField infoNum"
                type="number"
                step="0.5"
                min="0"
                value={info.previewStartTime}
                aria-label="Preview start time (seconds)"
                onchange={(e) =>
                  patch(
                    (i) =>
                      (i.previewStartTime = +(
                        e.currentTarget as HTMLInputElement
                      ).value),
                  )}
              />
              <span class="infoUnit">s</span>
              <span class="infoUnit infoPreviewLabel">Duration</span>
              <input
                class="settingField infoNum"
                type="number"
                step="0.5"
                min="0.5"
                value={info.previewDuration}
                aria-label="Preview duration (seconds)"
                onchange={(e) =>
                  patch(
                    (i) =>
                      (i.previewDuration = +(
                        e.currentTarget as HTMLInputElement
                      ).value),
                  )}
              />
              <span class="infoUnit">s</span>
              <button
                type="button"
                class="settingButton infoPreviewBtn"
                class:on={previewPlaying}
                disabled={!s.song.wave}
                onclick={togglePreview}
                title={previewPlaying ? "Stop preview" : "Play song preview"}
              >
                <Icon name={previewPlaying ? "pause" : "play"} />
                {previewPlaying ? "Stop" : "Play"}
              </button>
            </div>
          </div>
        </div>
      </section>

      <section class="infoCard">
        <h2>Map</h2>
        <div class="infoFields">
          <label class="infoField">
            <span>Format</span>
            <select
              class="settingSelect"
              value={s.format}
              onchange={(e) =>
                s.setFormat((e.currentTarget as HTMLSelectElement).value as SaveFormat)}
            >
              <option value="legacy">v3</option>
              <option value="v4">v4</option>
            </select>
          </label>
          {#if s.format !== "v4"}
            <label class="infoField">
              <span>Environment</span>
              <select
                class="settingSelect"
                value={info.environmentName}
                onchange={(e) =>
                  patch(
                    (i) =>
                      (i.environmentName = (
                        e.currentTarget as HTMLSelectElement
                      ).value),
                  )}
              >
                {#if !envNames.includes(info.environmentName)}
                  <option value={info.environmentName}>
                    {info.environmentName}
                  </option>
                {/if}
                {#each envNames as name (name)}
                  <option value={name}>{environmentTitle(name)}</option>
                {/each}
              </select>
            </label>
            <label class="infoField">
              <span>360° / 90° env</span>
              <select
                class="settingSelect"
                value={info.allDirectionsEnvironmentName}
                onchange={(e) =>
                  patch(
                    (i) =>
                      (i.allDirectionsEnvironmentName = (
                        e.currentTarget as HTMLSelectElement
                      ).value),
                  )}
              >
                {#if info.allDirectionsEnvironmentName && !envNames.includes(info.allDirectionsEnvironmentName)}
                  <option value={info.allDirectionsEnvironmentName}>
                    {info.allDirectionsEnvironmentName}
                  </option>
                {/if}
                {#each envNames as name (name)}
                  <option value={name}>{environmentTitle(name)}</option>
                {/each}
              </select>
            </label>
          {/if}
          <label class="infoField">
            <span>BPM</span>
            <input
              class="settingField infoNum"
              type="number"
              step="0.5"
              min="1"
              value={+info.bpm.toFixed(3)}
              onchange={(e) => {
                const n = +(e.currentTarget as HTMLInputElement).value;
                if (Number.isFinite(n) && n > 0) patch((i) => (i.bpm = n));
              }}
            />
          </label>
          <div class="infoField">
            <span>Color schemes</span>
            <div class="infoSchemeRow">
              <button
                type="button"
                class="settingButton"
                onclick={() => (schemesOpen = true)}
              >
                Edit color schemes ({info.colorSchemes.length})
              </button>
            </div>
          </div>
        </div>
      </section>
    </div>

    <section class="infoDiffsSection">
      <div class="infoDiffsHeader">
        <h2>Difficulties</h2>
        <div class="infoAddDiff">
          <select class="settingSelect" bind:value={newChar}>
            {#each CHARACTERISTICS as c (c)}
              <option value={c}>{characteristicName(c)}</option>
            {/each}
          </select>
          <select class="settingSelect" bind:value={newDiff}>
            {#each DIFFICULTIES as d (d)}
              <option value={d}>{difficultyLabel(d)}</option>
            {/each}
          </select>
          <label class="infoCopyToggle">
            <span class="switch">
              <input type="checkbox" bind:checked={copy} />
              <span class="slider"></span>
            </span>
            Copy current
          </label>
          <button
            type="button"
            class="settingButton"
            onclick={() => s.addDifficulty(newChar, newDiff, copy)}
          >
            Add difficulty
          </button>
        </div>
      </div>

      <div class="infoDiffGrid">
        {#each info.sets as set, si (set.characteristic)}
          {#each set.difficulties as d, di (d.difficulty)}
            {@const saved = s.diffs.find(
              (x) =>
                x.characteristic === set.characteristic &&
                x.difficulty === d.difficulty,
            )}
            {@const isCurrent =
              s.diffs.find((x) => x.current)?.filename === d.filename}
            {@const stats = jumpStats(info.bpm, d)}
            {@const diffKey = `${set.characteristic}:${d.difficulty}`}
            {@const label = customLabelOf(d)}
            {@const currentEnv = envForDiff(info, set.characteristic, d)}
            <div class="infoDiffCard" class:current={isCurrent}>
              <div class="infoDiffTop">
                <div class="infoDiffTitle">
                  <span class="infoDiffChar">
                    {characteristicName(set.characteristic)}
                  </span>
                  <input
                    class="infoDiffLabelInput"
                    type="text"
                    placeholder={difficultyLabel(d.difficulty)}
                    value={label}
                    aria-label="Difficulty label"
                    title="Click to set a custom difficulty label"
                    onchange={(e) =>
                      setCustomLabel(
                        si,
                        di,
                        (e.currentTarget as HTMLInputElement).value,
                      )}
                  />
                  <span class="infoDiffMeta">
                    {d.filename}{saved ? ` · ${saved.version.toLowerCase()}` : ""}
                  </span>
                </div>
                <div class="infoDiffActions">
                  <button
                    type="button"
                    class="settingButton"
                    onclick={() =>
                      s.selectDifficulty(set.characteristic, d.difficulty)}
                    disabled={isCurrent}
                  >
                    {isCurrent ? "Active" : "Edit"}
                  </button>
                  {#if confirmDelete === diffKey}
                    <button
                      type="button"
                      class="settingButton danger"
                      onclick={() => {
                        confirmDelete = null;
                        s.removeDifficulty(set.characteristic, d.difficulty);
                      }}
                    >
                      Confirm delete
                    </button>
                    <button
                      type="button"
                      class="settingButton"
                      onclick={() => (confirmDelete = null)}
                    >
                      Cancel
                    </button>
                  {:else}
                    <button
                      type="button"
                      class="settingButton danger"
                      disabled={totalDiffs <= 1}
                      title={totalDiffs <= 1
                        ? "Cannot delete the last difficulty"
                        : "Delete difficulty"}
                      onclick={() => (confirmDelete = diffKey)}
                    >
                      Delete
                    </button>
                  {/if}
                </div>
              </div>

              <div class="infoDiffBody">
                <div class="infoJumpRows">
                <div class="infoJumpRow">
                  <label class="infoJumpField" title="Reaction time (ms)">
                    <span>Reaction time</span>
                    <input
                      class="settingField"
                      type="number"
                      step="10"
                      min="50"
                      value={Math.round(stats.rtMs)}
                      onchange={(e) =>
                        setRt(si, di, +(e.currentTarget as HTMLInputElement).value)}
                    />
                  </label>
                  <label class="infoJumpField" title="Jump distance (m)">
                    <span>Jump distance</span>
                    <input
                      class="settingField"
                      type="number"
                      step="0.5"
                      min="1"
                      value={round2(stats.jd)}
                      onchange={(e) =>
                        setJd(si, di, +(e.currentTarget as HTMLInputElement).value)}
                    />
                  </label>
                </div>
                <div class="infoJumpRow">
                  <label class="infoJumpField" title="Note jump speed (m/s)">
                    <span>Note jump speed</span>
                    <input
                      class="settingField"
                      type="number"
                      step="0.5"
                      min="1"
                      value={d.njs}
                      onchange={(e) =>
                        patch(
                          (i) =>
                            (i.sets[si].difficulties[di].njs = +(
                              e.currentTarget as HTMLInputElement
                            ).value),
                        )}
                    />
                  </label>
                  <label class="infoJumpField" title="Start beat offset">
                    <span>Start beat offset</span>
                    <input
                      class="settingField"
                      type="number"
                      step="0.1"
                      value={d.offset}
                      onchange={(e) =>
                        patch(
                          (i) =>
                            (i.sets[si].difficulties[di].offset = +(
                              e.currentTarget as HTMLInputElement
                            ).value),
                        )}
                    />
                  </label>
                  <label class="infoJumpField" title="Half jump duration (beats)">
                    <span>Half jump duration</span>
                    <input
                      class="settingField"
                      type="number"
                      step="0.25"
                      min="0.25"
                      value={round3(stats.hjd)}
                      onchange={(e) =>
                        setHjd(si, di, +(e.currentTarget as HTMLInputElement).value)}
                    />
                  </label>
                </div>
              </div>

              <div class="infoDiffExtra">
                <label class="infoDiffField">
                  <span>Environment</span>
                  <select
                    class="settingSelect"
                    value={s.format === "v4"
                      ? currentEnv
                      : d.environment !== undefined
                        ? (info.environmentNames[d.environment] ?? "")
                        : ""}
                    onchange={(e) =>
                      setDiffEnv(
                        si,
                        di,
                        (e.currentTarget as HTMLSelectElement).value,
                      )}
                  >
                    {#if s.format !== "v4"}
                      <option value="">
                        Default ({environmentTitle(
                          set.characteristic === "360Degree" ||
                            set.characteristic === "90Degree"
                            ? info.allDirectionsEnvironmentName ||
                                info.environmentName
                            : info.environmentName,
                        )})
                      </option>
                    {/if}
                    {#if currentEnv && !envNames.includes(currentEnv)}
                      <option value={currentEnv}>{currentEnv}</option>
                    {/if}
                    {#each envNames as name (name)}
                      <option value={name}>{environmentTitle(name)}</option>
                    {/each}
                  </select>
                </label>

                <label class="infoDiffField">
                  <span>Color scheme</span>
                  <select
                    class="settingSelect"
                    value={d.colorScheme !== undefined &&
                    d.colorScheme >= 0 &&
                    d.colorScheme < info.colorSchemes.length
                      ? String(d.colorScheme)
                      : ""}
                    onchange={(e) => {
                      const v = (e.currentTarget as HTMLSelectElement).value;
                      patch((i) => {
                        if (v === "") delete i.sets[si].difficulties[di].colorScheme;
                        else i.sets[si].difficulties[di].colorScheme = +v;
                      });
                    }}
                  >
                    <option value="">Default</option>
                    {#each info.colorSchemes as cs, ci (ci)}
                      <option value={String(ci)}>{cs.name || `Scheme ${ci + 1}`}</option>
                    {/each}
                  </select>
                </label>

                {#if s.format === "v4"}
                  <label class="infoDiffField">
                    <span>Lightshow file</span>
                    <input
                      class="settingField"
                      type="text"
                      placeholder={`${d.difficulty}${set.characteristic}.lightshow.dat`}
                      value={d.lightshowFilename ?? ""}
                      onchange={(e) => {
                        const val = (
                          e.currentTarget as HTMLInputElement
                        ).value.trim();
                        patch((i) => {
                          if (val)
                            i.sets[si].difficulties[di].lightshowFilename = val;
                          else
                            delete i.sets[si].difficulties[di].lightshowFilename;
                        });
                      }}
                    />
                  </label>
                {/if}
              </div>
              </div>

              {#if s.format === "v4"}
                <div class="infoDiffAuthors">
                  <label class="infoDiffAuthorField">
                    <span>Mappers</span>
                    <input
                      class="settingField"
                      type="text"
                      value={d.mappers.join(", ")}
                      onchange={(e) =>
                        patch(
                          (i) =>
                            (i.sets[si].difficulties[di].mappers = splitNames(
                              (e.currentTarget as HTMLInputElement).value,
                            )),
                        )}
                    />
                  </label>
                  <label class="infoDiffAuthorField">
                    <span>Lighters</span>
                    <input
                      class="settingField"
                      type="text"
                      value={d.lighters.join(", ")}
                      onchange={(e) =>
                        patch(
                          (i) =>
                            (i.sets[si].difficulties[di].lighters = splitNames(
                              (e.currentTarget as HTMLInputElement).value,
                            )),
                        )}
                    />
                  </label>
                </div>
              {/if}
            </div>
          {/each}
        {/each}
      </div>
    </section>

    {#if s.warnings.length}
      <section class="infoCard">
        <h2>Warnings</h2>
        <ul class="warnings">
          {#each s.warnings as w, i (i)}<li>{w}</li>{/each}
        </ul>
      </section>
    {/if}
  </div>

  {#if schemesOpen}
    <ColorSchemesDialog
      {info}
      format={s.format}
      onPatch={patch}
      onClose={() => (schemesOpen = false)}
    />
  {/if}
{/if}
