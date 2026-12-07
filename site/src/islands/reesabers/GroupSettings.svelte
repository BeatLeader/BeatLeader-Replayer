<script lang="ts">
  import type { Snippet } from "svelte";
  import Icon from "#lib/Icon.svelte";
  import type { Group, PresetRecord } from "../../app/reesabers/types.ts";
  import type { ReeSabers } from "../../app/reesabers/reesabers.svelte.ts";
  import NumberInput from "./NumberInput.svelte";

  interface Props {
    ree: ReeSabers;
    listKey: string;
    index: number;
    preset: PresetRecord | undefined;
  }

  // A group's settings; edits land in the stored setup at once.
  let { ree, listKey, index, preset }: Props = $props();

  // CameraUtils VisibilityLayer (the layers a visibility override can name)
  const LAYERS = [
    "Default",
    "TransparentFX",
    "Ignore raycast",
    "Third person",
    "Water",
    "UI",
    "First person",
    "HMD only",
    "Note",
    "Note debris",
    "Avatar",
    "Obstacle",
    "Saber",
    "Neon light",
    "Environment",
    "Grab pass texture",
    "Cut effect particles",
    "Screen displacement",
    "Desktop only",
    "Non-reflected particles",
    "Environment physics",
    "Always visible",
    "Event",
    "Desktop only and reflected",
    "HMD only and reflected",
    "Fix MR alpha",
    "Always visible and reflected",
    "Don't show in external MR camera",
    "Players place",
    "Skybox",
    "MR foreground clip plane",
    "Reserved",
  ];

  const rs = $derived(ree.rs!);
  const g = $derived(ree.mine().equipped[listKey][index]);
  const files = $derived(rs.filesFor(preset, listKey));
  const colorType = $derived(g.colorSettings.type);
  // VisibilitySettings: hmd / desktop / reflections pick the layer in Simple mode only
  const flags = $derived(
    rs.VISIBILITY_FLAGS.filter(
      ([k]) =>
        g.visibility.mode === 0 ||
        !["hmd", "desktop", "reflections"].includes(k),
    ),
  );
  const twoHands = $derived(
    rs.categoryOf(rs.listOf(listKey)!.category)!.lists.length === 2,
  );

  function write(edit: (group: Group) => void) {
    ree.editList(listKey, (groups) => edit(groups[index]));
  }

  function reset() {
    ree.editList(
      listKey,
      (groups) =>
        (groups[index] = rs.newGroup(
          groups[index].presetId,
          groups[index].fileId,
        )),
    );
  }
</script>

{#snippet row(label: string, title: string, control: Snippet)}
  <div class="row" title={title || undefined}>
    <span class="rowLabel">{label}</span>{@render control()}
  </div>
{/snippet}

{#snippet select(
  names: string[],
  value: number,
  onchange: (value: number) => void,
)}
  <select
    class="settingSelect"
    onchange={(e) => onchange(Number(e.currentTarget.value))}
  >
    {#each names as name, k}<option value={String(k)} selected={k === value}>
        {name}
      </option>{/each}
  </select>
{/snippet}

{#snippet toggle(value: boolean, onchange: (value: boolean) => void)}
  <label class="switch">
    <input
      type="checkbox"
      checked={value}
      onchange={(e) => onchange(e.currentTarget.checked)}
    /><span class="slider"></span>
  </label>
{/snippet}

<div class="rsSettings">
  {#if files.length > 1}
    {#snippet file()}
      <select
        class="settingSelect"
        aria-label="Preset file"
        onchange={(e) =>
          write((x) => (x.fileId = Number(e.currentTarget.value)))}
      >
        {#each files as f}<option
            value={String(f.id)}
            selected={f.id === g.fileId}
          >
            {`${f.name} (${rs.ROOT_NAMES[f.rootType ?? -1] || f.rootType})`}
          </option>{/each}
      </select>
    {/snippet}
    {@render row("File", "Which of the preset's files this group uses.", file)}
  {/if}
  <div class="rsSubhead">Color</div>
  {#snippet mode()}{@render select(rs.COLOR_TYPES, colorType, (v) =>
      write((x) => (x.colorSettings.type = v)),
    )}{/snippet}
  {@render row(
    "Color mode",
    "Original keeps the preset's colors; Notes color takes the notes' colors.",
    mode,
  )}
  {#each rs.COLOR_INPUTS.filter((s) => !s.types || s.types.includes(colorType)) as spec}
    <NumberInput
      {spec}
      value={g.colorSettings[spec.key]}
      onchange={(v) => write((x) => (x.colorSettings[spec.key] = v))}
    />
  {/each}
  {#if colorType === rs.NOTES_COLOR}
    {#snippet source()}{@render select(
        rs.COLOR_SOURCES,
        g.colorSettings.colorSource,
        (v) => write((x) => (x.colorSettings.colorSource = v)),
      )}{/snippet}
    {@render row(
      "Color from",
      "Which hand's notes color the group takes.",
      source,
    )}
  {/if}
  <div class="rsSubhead">Tweaks</div>
  {#each rs.TWEAK_INPUTS as spec}
    <NumberInput
      {spec}
      value={g.tweaks[spec.key]}
      onchange={(v) => write((x) => (x.tweaks[spec.key] = v))}
    />
  {/each}
  {#snippet smoothing()}{@render toggle(g.ignoreSmoothing, (v) =>
      write((x) => (x.ignoreSmoothing = v)),
    )}{/snippet}
  {@render row(
    "Ignore smoothing",
    "In the game the group follows the hand without the mod's saber smoothing. The viewer has no smoothing, so it changes nothing here.",
    smoothing,
  )}
  <div class="rsSubhead">Visibility</div>
  {#snippet visibility()}{@render select(
      ["Simple", "Advanced"],
      g.visibility.mode,
      (v) => write((x) => (x.visibility.mode = v)),
    )}{/snippet}
  {@render row(
    "Mode",
    "Simple: where the group shows; Advanced: the one Unity layer it is drawn on.",
    visibility,
  )}
  {#if g.visibility.mode === 1}
    {#snippet layer()}
      <select
        class="settingSelect"
        aria-label="Layer"
        onchange={(e) => {
          const value = e.currentTarget.value;
          write(
            (x) =>
              (x.visibility.layerOverride =
                value === "" ? null : Number(value)),
          );
        }}
      >
        <option value="" selected={g.visibility.layerOverride === null}>
          Saber (default)
        </option>
        {#each LAYERS as name, n}<option
            value={String(n)}
            selected={g.visibility.layerOverride === n}
          >
            {`${n} ${name}`}
          </option>{/each}
      </select>
    {/snippet}
    {@render row("Layer", "The layer the group is drawn on.", layer)}
  {/if}
  {#each flags as [key, label]}
    {#snippet flag()}{@render toggle(!!g.visibility[key], (v) =>
        write((x) => (x.visibility[key] = v)),
      )}{/snippet}
    {@render row(label, "", flag)}
  {/each}
  <div class="buttonRow">
    <button type="button" class="settingButton" onclick={reset}>
      <Icon name="rotate-right" />Reset settings
    </button>
    {#if twoHands}
      <button
        type="button"
        class="settingButton"
        title="Put this group on the other hand too."
        onclick={() => ree.mirrorGroup(listKey, index)}
      >
        <Icon name="copy" />Copy to the other hand
      </button>
    {/if}
  </div>
</div>
