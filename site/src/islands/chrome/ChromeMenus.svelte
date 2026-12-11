<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import { setIcons } from "#lib/icons.ts";
  import type { ChromeView } from "./view.svelte.ts";

  interface Props {
    ui: ChromeView;
  }

  let { ui }: Props = $props();

  setIcons(() => ui.icons);

  const random = $derived(ui.randomView);
</script>

<div
  id="randomReplay"
  class="glass"
  style:display={random.shown ? "flex" : "none"}
>
  <div id="randomReplayControls">
    <img id="randomReplayImage" alt="" src={random.cover || undefined} />
    <div id="randomReplayButtons">
      <button
        id="randomReplayCancel"
        class="iconButton"
        title="Cancel random replay playing"
        onclick={() => ui.randomCancel()}
      >
        <Icon name="xmark" />
      </button>
      <button
        id="randomReplayReroll"
        class="iconButton"
        title="Reroll random selection"
        onclick={() => ui.randomReroll()}
      >
        <Icon name="rotate-right" />
      </button>
    </div>
  </div>
  <div id="randomReplayInfo">
    <a
      href={random.href}
      id="randomReplayNext"
      onclick={(event) => ui.randomPlayNow(event) && event.preventDefault()}
    >
      {random.countdown}
    </a>
    <span id="randomReplayPlayerName">{random.playerName}</span>
    <span id="randomReplaySongName">{random.songName}</span>
  </div>
</div>

<div
  id="ctxMenu"
  class="glass"
  class:open={ui.menuOpen}
  style:left={ui.menuX ? ui.menuX + "px" : undefined}
  style:top={ui.menuY ? ui.menuY + "px" : undefined}
  bind:this={ui.els.menu}
>
  <div class="panel-menu" role="menu">
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <div
      id="copyURL"
      class="menuitem"
      role="menuitem"
      tabindex="0"
      onclick={() => ui.copyLink(false, false)}
    >
      <span class="menuitem-icon"><Icon name="link" /></span><span
        class="menuitem-label"
      >
        Copy URL
      </span>
    </div>
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <div
      id="copyURLtime"
      class="menuitem"
      role="menuitem"
      tabindex="0"
      onclick={() => ui.copyLink(true, false)}
    >
      <span class="menuitem-icon"><Icon name="link" /></span><span
        class="menuitem-label"
      >
        Copy URL with time and speed
      </span>
    </div>
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <div
      id="addToPlaylist"
      class="menuitem"
      role="menuitem"
      tabindex="0"
      style:display={ui.addToPlaylistShown ? undefined : "none"}
      onclick={() => ui.menuAddToPlaylist()}
    >
      <span class="menuitem-icon"><Icon name="list-ul" /></span><span
        class="menuitem-label"
      >
        Add to playlist
      </span>
    </div>
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <div
      id="copyURLcamera"
      class="menuitem"
      role="menuitem"
      tabindex="0"
      onclick={() => ui.copyLink(true, true)}
    >
      <span class="menuitem-icon"><Icon name="link" /></span><span
        class="menuitem-label"
      >
        Copy URL with time, speed, JD and camera
      </span>
    </div>
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <div
      id="openInApp"
      class="menuitem"
      role="menuitem"
      tabindex="0"
      title="The Beat Saber Replayer app (the desktop player) at this time, speed, JD and camera"
      style:display={ui.appLinks ? undefined : "none"}
      onclick={() => ui.menuOpenInApp()}
    >
      <span class="menuitem-icon"><Icon name="up-right" /></span><span
        class="menuitem-label"
      >
        Open in the app
      </span>
    </div>
  </div>
</div>
