<script lang="ts">
  import { setIcons, type IconPaths } from "#lib/icons.ts";
  import { hasProfileRole } from "../../app/settings/colors.ts";
  import type {
    ReeSabers,
    Scope,
  } from "../../app/reesabers/reesabers.svelte.ts";
  import PresetBrowser from "./PresetBrowser.svelte";
  import ProfileBox from "./ProfileBox.svelte";
  import SetupEditor from "./SetupEditor.svelte";

  interface Props {
    ree: ReeSabers;
    scope: Scope;
    icons: IconPaths;
  }

  // A tab's ReeSabers sub-tab: what shows and whose setup, the viewer's own setup or the presets, the BeatLeader profile.
  let { ree, scope, icons }: Props = $props();
  setIcons(() => icons);

  const VIEWS: ["setup" | "browse", string][] = [
    ["setup", "My setup"],
    ["browse", "Browse presets"],
  ];

  const lines = $derived(ree.lines(scope));
  const show = $derived(ree.showControl());
  const player = $derived(ree.playerSetup);
  const playerLine = $derived(ree.playerLine());
  const localNotice = $derived(ree.localNotice());
  const refusal = $derived(ree.pickRefusal());
  const hasAccess = $derived(
    !!ree.user && hasProfileRole((ree.user as { role?: string }).role),
  );

  $effect(() => {
    if (player && player.setup) ree.fetchNames(player.setup);
  });
</script>

<div class="rsRoot">
  {#if !hasAccess}
    <ProfileBox {ree} />
  {/if}
  <p class="hint rsStatus" role="status">{lines.status}</p>
  <p class="hint error">{lines.errors}</p>
  <p class="hint">{lines.note}</p>
  <div
    class="row"
    title="Whose ReeSabers setup shows: the replay player's, yours, or none."
  >
    <span class="rowLabel">Show</span>
    <div
      class="segmented rsSegmented"
      role="group"
      aria-label="ReeSabers source"
    >
      {#each ree.rs!.SOURCES as [key, name]}
        {@const off = key === "player" ? show.playerOff : null}
        <button
          type="button"
          class={key === show.source ? "active" : ""}
          disabled={ree.locked || !!off}
          title={off}
          aria-pressed={key === show.source ? "true" : "false"}
          onclick={() => ree.setSource(key)}
        >
          {name}
        </button>
      {/each}
    </div>
  </div>
  {#if ree.locked && ree.url}
    {@const url = ree.url}
    <p class="hint">
      This page's link sets it ({url.text}).{#if url.setup}{@const setup =
          url.setup}<button
          type="button"
          class="linkButton inlineLink"
          disabled={!!refusal}
          title={refusal}
          onclick={() => ree.keep(setup)}
        >
          Keep it as mine
        </button>{/if}
    </p>
  {/if}
  {#if playerLine.copy && player && player.setup}
    {@const setup = player.setup}
    <p class="hint">
      {`${playerLine.text} `}<button
        type="button"
        class="linkButton inlineLink"
        disabled={!!refusal}
        title={refusal}
        onclick={() => ree.keep(setup)}
      >
        Copy to mine
      </button>
    </p>
  {:else}
    <p class="hint">{playerLine.text}</p>
  {/if}
  <div class="segmented rsSegmented rsViews" role="tablist">
    {#each VIEWS as [key, name]}
      <button
        type="button"
        role="tab"
        class={scope.view === key ? "active" : ""}
        aria-selected={scope.view === key ? "true" : "false"}
        onclick={() => ree.show(scope, key)}
      >
        {name}
      </button>
    {/each}
  </div>
  {#if scope.view === "browse"}
    <PresetBrowser {ree} {scope} />
  {:else}
    <SetupEditor {ree} {scope} />
  {/if}
  {#if localNotice}<p class="hint rsLocalNotice">{localNotice}</p>{/if}
  {#if hasAccess}
    <ProfileBox {ree} />
  {/if}
</div>
