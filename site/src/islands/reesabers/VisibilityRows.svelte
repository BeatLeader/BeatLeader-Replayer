<script lang="ts">
  import type { Snippet } from "svelte";
  import type {
    SetupModule,
    Visibility,
    VisibilityOf,
  } from "../../app/reesabers/types.ts";

  interface Props {
    rs: SetupModule;
    visibility: Visibility;
    of: VisibilityOf;
    // the mode's title: what the settings place
    what: string;
    edit: (change: (visibility: Visibility) => void) => void;
  }

  // VisibilitySettings, a group's or a base game effect's: the mode, Advanced's layer, the flags that change what
  // the viewer draws.
  let { rs, visibility, of, what, edit }: Props = $props();

  const advanced = $derived(visibility.mode === rs.VISIBILITY_ADVANCED);
  const flags = $derived(
    rs.VISIBILITY_FLAGS.filter(([k]) =>
      (rs.VISIBILITY_SHOWN[of][visibility.mode] ?? []).includes(k),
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
    {#each rs.VISIBILITY_MODES as name, k}<option
        value={String(k)}
        selected={k === visibility.mode}
      >
        {name}
      </option>{/each}
  </select>
{/snippet}
{@render row("Mode", what, mode)}
{#if advanced}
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
      {#each rs.VISIBILITY_LAYERS as name, n}<option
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
