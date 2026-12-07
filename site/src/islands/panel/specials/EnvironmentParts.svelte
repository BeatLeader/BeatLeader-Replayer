<script lang="ts">
  import type { EnvPart } from "../../../app/settings/viewer.ts";
  import type { Special } from "../panel.ts";
  import { usePanel } from "../context.ts";

  interface Props {
    item: Extract<Special, { special: "environmentParts" }>;
  }

  let { item }: Props = $props();

  const GROUPS = [
    [
      "lights",
      "Lights",
      "The environment’s light groups. A hidden group’s lights are gone; the light show plays on.",
    ],
    [
      "objects",
      "Objects",
      "The environment’s buildings, floor and platform. Lights mounted on a hidden object keep shining.",
    ],
    [
      "atmosphere",
      "Atmosphere",
      "Smoke, dust, the sky’s glow and the light on surfaces.",
    ],
  ];

  const panel = usePanel();
  // src/app/settings/viewer.ts's, once the island is in
  const viewer = $derived(panel.mounted ? (panel.views.viewer ?? null) : null);
  const list = $derived(viewer?.parts.list ?? []);
  const hidden = $derived(new Set(viewer?.parts.hidden ?? []));
  const groups = $derived(
    GROUPS.flatMap(([group, name, title]) => {
      const parts: EnvPart[] = list.filter((p) => p.group === group);
      return parts.length
        ? [
            {
              group,
              name,
              title,
              parts,
              shown: parts.filter((p) => !hidden.has(p.key)).length,
            },
          ]
        : [];
    }),
  );
</script>

<h3
  id="envPartsHead"
  class={{ partsHidden: list.some((p) => hidden.has(p.key)) }}
>
  {item.label}
  <span class="envPartsAll">
    <button
      type="button"
      id="envPartsShowAll"
      class="sectionAll"
      title="Show every part of this environment"
      hidden={viewer ? !list.length : undefined}
      onclick={() => viewer?.hideAllParts(false)}
    >
      Show all
    </button>
    <button
      type="button"
      id="envPartsHideAll"
      class="sectionAll"
      title="Hide every part of this environment: only the notes, walls, sabers and HUD stay"
      hidden={viewer ? !list.length : undefined}
      onclick={() => viewer?.hideAllParts(true)}
    >
      Hide all
    </button>
  </span>
</h3>
<div id="envParts">
  {#if viewer && !list.length}
    <p class="hint">The loaded environment’s parts show here.</p>
  {:else if viewer}
    {#each groups as group (group.group)}
      <div class="envPartGroup">
        <div class="row envPartGroupRow" title={group.title}>
          <span class="rowLabel">
            <b>
              {group.name}
            </b>{#if group.shown > 0 && group.shown < group.parts.length}<span
                class="envPartsMixed"
              >
                some hidden
              </span>{/if}
          </span><label class="switch">
            <input
              type="checkbox"
              data-group={group.group}
              aria-label={group.title}
              checked={group.shown > 0}
              onchange={(event) =>
                viewer.showParts(
                  group.parts.map((p) => p.key),
                  event.currentTarget.checked,
                )}
            /><span class="slider"></span>
          </label>
        </div>
        {#each group.parts as part (part.key)}
          <div class="row envPartRow" title="{part.name}: show or hide">
            <span class="rowLabel">{part.name}</span><label class="switch">
              <input
                type="checkbox"
                data-part={part.key}
                aria-label="{part.name}: show or hide"
                checked={!hidden.has(part.key)}
                onchange={(event) =>
                  viewer.showParts([part.key], event.currentTarget.checked)}
              /><span class="slider"></span>
            </label>
          </div>
        {/each}
      </div>
    {/each}
  {/if}
</div>
