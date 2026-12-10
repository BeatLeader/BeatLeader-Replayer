<script lang="ts">
  import type { Snippet } from "svelte";
  import type { SetupModule, Visibility } from "../../app/reesabers/types.ts";

  interface Props {
    rs: SetupModule;
    visibility: Visibility;
    // the mode's title: what the settings place
    what: string;
    edit: (change: (visibility: Visibility) => void) => void;
  }

  // VisibilitySettings, a group's or a base game effect's: the mode, Advanced's layer, the flags.
  let { rs, visibility, what, edit }: Props = $props();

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

  // hmd / desktop / reflections pick the layer in Simple mode only
  const flags = $derived(
    rs.VISIBILITY_FLAGS.filter(
      ([k]) =>
        visibility.mode === 0 || !["hmd", "desktop", "reflections"].includes(k),
    ),
  );
</script>

{#snippet row(label: string, title: string, control: Snippet)}
  <div class="row" title={title || undefined}>
    <span class="rowLabel">{label}</span>{@render control()}
  </div>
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

{#snippet mode()}
  <select
    class="settingSelect"
    aria-label="Visibility mode"
    onchange={(e) => {
      const value = Number(e.currentTarget.value);
      edit((v) => (v.mode = value));
    }}
  >
    {#each ["Simple", "Advanced"] as name, k}<option
        value={String(k)}
        selected={k === visibility.mode}
      >
        {name}
      </option>{/each}
  </select>
{/snippet}
{@render row("Mode", what, mode)}
{#if visibility.mode === 1}
  {#snippet layer()}
    <select
      class="settingSelect"
      aria-label="Layer"
      onchange={(e) => {
        const value = e.currentTarget.value;
        edit((v) => (v.layerOverride = value === "" ? null : Number(value)));
      }}
    >
      <option value="" selected={visibility.layerOverride === null}>
        Saber (default)
      </option>
      {#each LAYERS as name, n}<option
          value={String(n)}
          selected={visibility.layerOverride === n}
        >
          {`${n} ${name}`}
        </option>{/each}
    </select>
  {/snippet}
  {@render row("Layer", "The layer it is drawn on.", layer)}
{/if}
{#each flags as [key, label]}
  {#snippet flag()}{@render toggle(!!visibility[key], (v) =>
      edit((x) => (x[key] = v)),
    )}{/snippet}
  {@render row(label, "", flag)}
{/each}
