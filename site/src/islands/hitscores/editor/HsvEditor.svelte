<script lang="ts">
  import { tick, untrack } from "svelte";
  import Icon from "#lib/Icon.svelte";
  import { setIcons, type IconPaths } from "#lib/icons.ts";
  import type { HitScoreConfigs } from "../../../app/hud/hit-score-configs.svelte.ts";
  import { sessionFor } from "./session.svelte.ts";
  import StartDialog from "./StartDialog.svelte";
  import VisualEditor from "./VisualEditor.svelte";

  interface Props {
    configs: HitScoreConfigs;
    icons: IconPaths;
    host: HTMLElement;
  }

  // The Hit scores tab's editor of the selected config (HitScoreVisualizer: github.com/ErisApps/HitScoreVisualizer, MIT,
  // (c) 2020 Eris).
  let { configs, icons, host }: Props = $props();
  setIcons(() => icons);

  const entry = $derived(configs.selected);
  const session = $derived(entry ? sessionFor(configs, entry) : null);

  // the list's New and Edit bring the editor into view
  $effect(() => {
    const to = configs.scrollTo;
    if (!to) return;
    untrack(() => (configs.scrollTo = null));
    tick().then(() => {
      if (to === "start")
        host
          .querySelector(".hsvStart")
          ?.scrollIntoView({ block: "nearest", behavior: "smooth" });
      else
        requestAnimationFrame(() =>
          host.scrollIntoView({ block: "start", behavior: "smooth" }),
        );
    });
  });
</script>

{#if configs.creating}
  <StartDialog {configs} />
{/if}
{#if entry}
  {#if !entry.json}
    <p class="hint">
      {entry.kind === "game"
        ? "The game's own look has no config to edit."
        : "Loading..."}
    </p>
  {:else}
    {#if !entry.editable}
      {@const json = entry.json}
      <p class="hint">{entry.name} is built in.</p>
      <button
        class="settingButton"
        onclick={() => configs.addLocal(`${entry.name} (copy)`, json)}
      >
        <Icon name="copy" /> Copy to edit
      </button>
    {/if}
    {#if entry.local}
      {@const local = entry.local}
      <div class="row">
        <span class="rowLabel">Name</span><input
          type="text"
          class="hsvText"
          value={local.name}
          maxlength="64"
          oninput={(e) => configs.renameLocal(local, e.currentTarget.value)}
        />
      </div>
    {/if}
    {#if session}
      {#key session}
        <div class="hsvVisual"><VisualEditor {session} /></div>
      {/key}
    {/if}
  {/if}
{/if}
