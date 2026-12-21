<script lang="ts">
  import { untrack } from "svelte";
  import type { EditorState } from "../state/state.svelte.ts";
  import type { InfoDoc, SaveFormat } from "../state/model.ts";
  import { ENVIRONMENTS } from "../state/environments.ts";
  import {
    characteristicName,
    difficultyLabel,
    difficultyName,
    environmentTitle,
  } from "../labels.ts";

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
  let newChar = $state("Standard");
  let newDiff = $state("Expert");
  let copy = $state(true);

  const TEXT: [keyof InfoDoc, string][] = [
    ["songName", "Song name"],
    ["songSubName", "Subtitle"],
    ["songAuthorName", "Artist"],
    ["levelAuthorName", "Mapper(s)"],
  ];

  function patch(change: (info: InfoDoc) => void) {
    if (!s.info) return;
    const info: InfoDoc = JSON.parse(JSON.stringify(s.info));
    change(info);
    s.setInfo(info);
  }
  const envNames = Object.keys(ENVIRONMENTS).sort((a, b) =>
    environmentTitle(a).localeCompare(environmentTitle(b)),
  );
  const names = (text: string) =>
    text
      .split(",")
      .map((n) => n.trim())
      .filter(Boolean);

  let picker: HTMLInputElement | undefined = $state();
  let coverUrl: string | null = $state(null);
  $effect(() => {
    void s.coverRevision;
    let live = true;
    let url: string | null = null;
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
  <h2>Song</h2>
  {#each TEXT as [key, label] (key)}
    <div class="ed-row">
      <label for={`i-${key}`}>{label}</label>
      <input
        class="settingField"
        id={`i-${key}`}
        style="flex:1"
        value={info[key] as string}
        onchange={(e) =>
          patch(
            (i) => ((i[key] as string) = (e.target as HTMLInputElement).value),
          )}
      />
    </div>
  {/each}
  <div class="ed-row">
    <label
      for="i-preview"
      title="The part of the song the game plays in the song list: from, for how long"
    >
      Preview
    </label>
    <input
      class="settingField"
      id="i-preview"
      type="number"
      step="0.5"
      value={info.previewStartTime}
      onchange={(e) =>
        patch(
          (i) => (i.previewStartTime = +(e.target as HTMLInputElement).value),
        )}
    />
    <span>s, for</span>
    <input
      class="settingField"
      id="i-preview-d"
      type="number"
      step="0.5"
      value={info.previewDuration}
      onchange={(e) =>
        patch(
          (i) => (i.previewDuration = +(e.target as HTMLInputElement).value),
        )}
      aria-label="Preview length"
    />
    <span>s</span>
  </div>
  <div class="ed-row">
    <span
      class="label"
      title="The picture the game shows with the song. BeatSaver takes square JPG or PNG covers of 256 px or more"
    >
      Cover
    </span>
    {#if coverUrl}<img class="cover-thumb" src={coverUrl} alt="" />{:else}<span
        class="cover-thumb"
      ></span>{/if}
    <button
      class="settingButton"
      style="margin-left:auto"
      title="A JPG or PNG image from this computer"
      onclick={() => picker?.click()}
    >
      Pick…
    </button>
    {#if info.coverImageFilename}
      <button class="settingButton" onclick={() => s.removeCover()}>
        Remove
      </button>
    {/if}
    <input
      bind:this={picker}
      type="file"
      accept="image/*"
      hidden
      onchange={(e) => {
        const input = e.target as HTMLInputElement;
        const file = input.files?.[0];
        input.value = "";
        if (file) void s.pickCover(file);
      }}
    />
  </div>

  <h2>Map</h2>
  <div class="ed-row">
    <label for="i-env">Environment</label>
    <select
      class="settingSelect"
      id="i-env"
      title="The stage the map plays on. The Lights tab shows its lanes"
      value={info.environmentName}
      onchange={(e) =>
        patch(
          (i) => (i.environmentName = (e.target as HTMLSelectElement).value),
        )}
    >
      {#if !envNames.includes(info.environmentName)}<option
          value={info.environmentName}
        >
          {info.environmentName}
        </option>{/if}
      {#each envNames as name (name)}
        <option value={name}>{environmentTitle(name)}</option>
      {/each}
    </select>
  </div>

  <div class="ed-row">
    <label
      for="i-format"
      title="v3: what mods (Chroma, Noodle Extensions) read; difficulties opened as v2 stay v2. v4: the game's own newest format, with mappers and lighters per difficulty and eased color changes; every difficulty shares one tempo"
    >
      Save as
    </label>
    <select
      class="settingSelect"
      id="i-format"
      value={s.format}
      onchange={(e) =>
        s.setFormat((e.target as HTMLSelectElement).value as SaveFormat)}
    >
      <option value="legacy">v3: mods read it</option>
      <option value="v4">v4: the game's newest</option>
    </select>
  </div>

  <h2>Difficulties</h2>
  {#each info.sets as set, si (set.characteristic)}
    {#each set.difficulties as d, di (d.difficulty)}
      {@const saved = s.diffs.find(
        (x) =>
          x.characteristic === set.characteristic &&
          x.difficulty === d.difficulty,
      )}
      <div class="box">
        <div class="ed-row">
          <strong
            title={`${d.filename}${saved ? ` · ${saved.version.toLowerCase()}` : ""}`}
          >
            {difficultyName(set.characteristic, d.difficulty)}
          </strong>
          <button
            class="settingButton"
            style="margin-left:auto"
            onclick={() => s.selectDifficulty(set.characteristic, d.difficulty)}
            disabled={s.diffs.find((x) => x.current)?.filename === d.filename}
          >
            Edit
          </button>
        </div>
        <div class="ed-row">
          <label
            for={`njs-${si}-${di}`}
            title="How fast the notes come at the player (note jump speed, m/s)"
          >
            Note speed
          </label>
          <input
            class="settingField"
            id={`njs-${si}-${di}`}
            type="number"
            step="0.5"
            value={d.njs}
            onchange={(e) =>
              patch(
                (i) =>
                  (i.sets[si].difficulties[di].njs = +(
                    e.target as HTMLInputElement
                  ).value),
              )}
          />
          <label
            for={`off-${si}-${di}`}
            class="inline"
            title="Beats added to when the notes appear: more is earlier and farther away"
          >
            Offset
          </label>
          <input
            class="settingField"
            id={`off-${si}-${di}`}
            type="number"
            step="0.1"
            value={d.offset}
            onchange={(e) =>
              patch(
                (i) =>
                  (i.sets[si].difficulties[di].offset = +(
                    e.target as HTMLInputElement
                  ).value),
              )}
          />
        </div>
        {#if s.format === "v4"}
          <div class="ed-row">
            <label for={`map-${si}-${di}`}>Mappers</label>
            <input
              class="settingField"
              id={`map-${si}-${di}`}
              style="flex:1"
              placeholder={info.levelAuthorName}
              value={d.mappers.join(", ")}
              onchange={(e) =>
                patch(
                  (i) =>
                    (i.sets[si].difficulties[di].mappers = names(
                      (e.target as HTMLInputElement).value,
                    )),
                )}
            />
          </div>
          <div class="ed-row">
            <label for={`light-${si}-${di}`}>Lighters</label>
            <input
              class="settingField"
              id={`light-${si}-${di}`}
              style="flex:1"
              value={d.lighters.join(", ")}
              onchange={(e) =>
                patch(
                  (i) =>
                    (i.sets[si].difficulties[di].lighters = names(
                      (e.target as HTMLInputElement).value,
                    )),
                )}
            />
          </div>
        {/if}
      </div>
    {/each}
  {/each}
  <div class="ed-row">
    <select class="settingSelect" bind:value={newChar}>
      {#each CHARACTERISTICS as c (c)}<option value={c}>
          {characteristicName(c)}
        </option>{/each}
    </select>
    <select class="settingSelect" bind:value={newDiff}>
      {#each DIFFICULTIES as d (d)}<option value={d}>
          {difficultyLabel(d)}
        </option>{/each}
    </select>
    <label>
      <span class="switch">
        <input type="checkbox" bind:checked={copy} /><span class="slider"
        ></span>
      </span> copy the current one
    </label>
    <button
      class="settingButton"
      onclick={() => s.addDifficulty(newChar, newDiff, copy)}
    >
      Add difficulty
    </button>
  </div>

  {#if s.warnings.length}
    <h2>Opened with notes</h2>
    <ul class="warnings">
      {#each s.warnings as w, i (i)}<li>{w}</li>{/each}
    </ul>
  {/if}
{/if}
