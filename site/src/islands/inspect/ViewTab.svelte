<script lang="ts">
  import type { Follow, Side } from "../../app/anticheat/free-view.ts";
  import type {
    Figures,
    FlatOptions,
    InspectTool,
    Markers,
    SceneOptions,
  } from "./inspect.svelte.ts";

  interface Props {
    tool: InspectTool;
  }

  let { tool }: Props = $props();

  const MARKERS: [Markers, string][] = [
    ["models", "Models"],
    ["dots", "Dots"],
    ["blades", "Dots and blades"],
  ];
  const FIGURES: [Figures, string][] = [
    ["none", "None"],
    ["flagged", "Flagged"],
    ["all", "Every cut"],
  ];
  const SIDES: [Side, string][] = [
    ["back", "Back"],
    ["front", "Front"],
    ["left", "Left"],
    ["right", "Right"],
    ["top", "Top"],
    ["bottom", "Bottom"],
  ];
  const FOLLOWS: [Follow, string][] = [
    ["room", "The room"],
    ["head", "The head"],
    ["sabers", "Both sabers"],
    ["left", "The left saber"],
    ["right", "The right saber"],
    ["cut", "The picked cut"],
  ];

  type SceneSwitch = {
    [K in keyof SceneOptions]: SceneOptions[K] extends boolean ? K : never;
  }[keyof SceneOptions];

  const SWITCHES: [SceneSwitch, string, string?][] = [
    [
      "boxes",
      "Hitboxes",
      "The box a good cut has to reach, and inside it the box that counts a bad cut",
    ],
    ["frames", "A dot on every recorded frame"],
    ["hilts", "The hands' paths too"],
    ["floor", "Floor grid"],
    [
      "placeNotes",
      "Notes where they were cut",
      "When the recording has no right player height, the notes stand where the cuts were made",
    ],
  ];

  const comparing = $derived(tool.ghosts.length > 0);
  const motion = $derived(tool.motion);
  const HAND_NAMES = ["Left", "Right"];

  const seconds = (value: number) => (value ? `${value.toFixed(1)} s` : "Off");
</script>

{#snippet choice(
  label: string,
  options: [string, string][],
  value: string,
  set: (value: string) => void,
)}
  <div class="inspectChoice">
    <span>{label}</span>
    <span class="segmented renderChoice" role="group" aria-label={label}>
      {#each options as [option, name] (option)}<button
          type="button"
          class={[value === option && "active"]}
          aria-pressed={value === option}
          onclick={() => set(option)}
        >
          {name}
        </button>{/each}
    </span>
  </div>
{/snippet}

{#snippet range(label: string, key: "hold" | "path" | "ahead", max: number)}
  <label class="inspectRange">
    <span>{label}</span>
    <input
      type="range"
      class="settingRange"
      style:--fill="{(tool.scene[key] / max) * 100}%"
      min="0"
      {max}
      step="0.1"
      value={tool.scene[key]}
      oninput={(event) =>
        tool.setScene({ [key]: event.currentTarget.valueAsNumber })}
    />
    <output>{seconds(tool.scene[key])}</output>
  </label>
{/snippet}

{#snippet toggle(
  label: string,
  checked: boolean,
  set: (on: boolean) => void,
  title?: string,
)}
  <label class="inspectSwitch" {title}>
    <span>{label}</span>
    <span class="switch">
      <input
        type="checkbox"
        {checked}
        onchange={(event) => set(event.currentTarget.checked)}
      /><span class="slider"></span>
    </span>
  </label>
{/snippet}

<div class="inspectScroll">
  {@render choice("Sabers and headset", MARKERS, tool.scene.markers, (value) =>
    tool.setScene({ markers: value as Markers }),
  )}
  {@render choice("Cuts in the scene", FIGURES, tool.scene.cuts, (value) =>
    tool.setScene({ cuts: value as Figures }),
  )}
  {#if tool.scene.cuts !== "none"}{@render range(
      "They stay for",
      "hold",
      3,
    )}{/if}
  {@render range("Path behind", "path", 5)}
  {@render range("Path ahead", "ahead", 5)}
  {#each SWITCHES as [key, label, title] (key)}
    {@render toggle(
      label,
      tool.scene[key],
      (on) => tool.setScene({ [key]: on }),
      title,
    )}
  {/each}
  {#if comparing}
    {@render toggle("Lines between the recordings", tool.scene.links, (on) =>
      tool.setScene({ links: on }),
    )}
  {/if}

  <p class="inspectHeading">Flat view</p>
  {@render toggle(
    "Flat view",
    tool.view !== null,
    () => tool.toggleView(),
    "No perspective: sizes and distances read the same anywhere on the screen",
  )}
  <div class="inspectSides" role="group" aria-label="Look from">
    {#each SIDES as [side, label] (side)}
      <button
        type="button"
        class="settingButton"
        onclick={() => tool.look(side)}
      >
        {label}
      </button>
    {/each}
  </div>
  <label class="inspectChoice">
    <span>Follows</span>
    <select
      class="settingSelect"
      value={tool.view?.follow ?? "room"}
      onchange={(event) => tool.follow(event.currentTarget.value as Follow)}
    >
      {#each FOLLOWS as [follow, label] (follow)}
        <option value={follow} disabled={follow === "cut" && !tool.picked}>
          {label}
        </option>
      {/each}
    </select>
  </label>
  {#if tool.view}
    {@const view = tool.view}
    <label class="inspectRange">
      <span>Depth shown</span>
      <input
        type="range"
        class="settingRange"
        style:--fill="{((Math.log10(view.depth) + 1) / 3) * 100}%"
        min="-1"
        max="2"
        step="0.05"
        value={Math.log10(view.depth)}
        oninput={(event) =>
          tool.setView({
            ...view,
            depth: 10 ** event.currentTarget.valueAsNumber,
          })}
      />
      <output>{(view.depth * 2).toFixed(view.depth < 5 ? 1 : 0)} m</output>
    </label>
    {#each [["objectsOnly", "Hide the environment"], ["grid", "Grid"]] as [keyof FlatOptions, string][] as [key, label] (key)}
      {@render toggle(label, tool.flat[key], (on) =>
        tool.setFlat({ [key]: on }),
      )}
    {/each}
    <p class="inspectNote dim">
      Drag to move, drag with the right button or Shift to turn, scroll to zoom.
    </p>
  {/if}

  {#if motion}
    <p class="inspectHeading">Now</p>
    <dl class="inspectNow">
      <div>
        <dt>Frame</dt>
        <dd>{motion.frame + 1} of {motion.frames}</dd>
        <dd>
          {motion.gap === null ? "" : `${(motion.gap * 1000).toFixed(1)} ms`}
        </dd>
      </div>
      <div>
        <dt></dt>
        {#each HAND_NAMES as name (name)}<dd>{name}</dd>{/each}
      </div>
      <div>
        <dt>Tip speed</dt>
        {#each motion.hands as hand, i (i)}<dd>
            {hand.speed === null ? "–" : `${hand.speed.toFixed(1)} m/s`}
          </dd>{/each}
      </div>
      <div>
        <dt>Blade turns</dt>
        {#each motion.hands as hand, i (i)}<dd>
            {hand.turn === null ? "–" : `${hand.turn.toFixed(0)}°/s`}
          </dd>{/each}
      </div>
    </dl>
  {/if}
</div>
