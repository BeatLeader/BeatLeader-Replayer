<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import { setIcons, type IconPaths } from "#lib/icons.ts";
  import { hasProfileRole } from "../../app/settings/colors.ts";
  import type { HitScoreConfigs } from "../../app/hud/hit-score-configs.svelte.ts";

  interface Props {
    configs: HitScoreConfigs;
    icons: IconPaths;
  }

  let { configs, icons }: Props = $props();
  setIcons(() => icons);

  const selected = $derived(configs.selected);
</script>

{#if !configs.user}
  <p class="hint">Log in on BeatLeader to keep your configs in your profile.</p>
{:else if !configs.server}
  <p class="hint">
    {configs.serverError || "Your BeatLeader configs could not be loaded."}
  </p>
{:else}
  <p class="hint">
    {configs.server.length} of 20 configs. {hasProfileRole(configs.user.role)
      ? "The one marked ★ shows on your replays for everyone (with Apply player's settings)."
      : "Viewers see your picked config once your profile has a supporter role."}
  </p>
  {#each configs.server as info (info.id)}
    <div class="hsvServerRow">
      <span class="hsvName">{info.name}</span>
      <span class="hsvTag">{Math.round((info.size || 0) / 102.4) / 10} KB</span>
      <button
        class="iconButton"
        title={info.selected
          ? "Shows on your replays (click to stop)"
          : "Show on your replays"}
        aria-pressed={info.selected ? "true" : "false"}
        onclick={() => configs.serverSelect(info)}
      >
        <Icon name="star" />
      </button>
      <button
        class="iconButton"
        title={info.isPublic
          ? "Public: anyone can open it by its link (click to make it private)"
          : "Private (click to make it public)"}
        onclick={() => configs.serverUpdate(info, { isPublic: !info.isPublic })}
      >
        <Icon name={info.isPublic ? "globe" : "lock"} />
      </button>
      <button
        class="iconButton"
        title="Copy its link"
        onclick={() => configs.copyLink(info)}
      >
        <Icon name="link" />
      </button>
      <button
        class="iconButton"
        title="Rename"
        onclick={() => configs.rename(info)}
      >
        <Icon name="pen" />
      </button>
      <button
        class="iconButton"
        title="Delete"
        onclick={() => configs.serverDelete(info)}
      >
        <Icon name="trash-can" />
      </button>
    </div>
  {/each}
  {#if selected?.local}
    <button
      class="settingButton"
      onclick={() => configs.saveToServer(selected)}
    >
      Save "{selected.name}" to BeatLeader
    </button>
  {/if}
{/if}
