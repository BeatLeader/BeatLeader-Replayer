<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import { parseBeat } from "../../lib/beat-parse.ts";
  import { setIcons } from "#lib/icons.ts";
  import ClipRange from "../clip/ClipRange.svelte";
  import InspectMarks from "../inspect/InspectMarks.svelte";
  import Bookmarks from "./map-view/Bookmarks.svelte";
  import LeaderboardButton from "./map-view/LeaderboardButton.svelte";
  import MapEditButton from "./map-view/MapEditButton.svelte";
  import PlayerChip from "./details/PlayerChip.svelte";
  import PreviewChip from "./preview/PreviewChip.svelte";
  import SeekSteps from "./map-view/SeekSteps.svelte";
  import SongChip from "./details/SongChip.svelte";
  import SpeedControl from "./playback/SpeedControl.svelte";
  import Timeline from "./playback/Timeline.svelte";
  import VolumeControl from "./playback/VolumeControl.svelte";
  import type { ChromeView } from "./view.svelte.ts";

  interface Props {
    ui: ChromeView;
  }

  let { ui }: Props = $props();

  setIcons(() => ui.icons);

  const skip = $derived(ui.introView.kind);
  const collapsed = $derived(ui.overlayMode === "collapsed");
  const effects = $derived(ui.mapTools?.effects.state ?? null);

  $effect(() => {
    const { barRow, barLeft, barMid, barRight, infoChips } = ui.els;
    if (ui.timeCentered) barRow.insertBefore(barMid, barRight);
    else barLeft.insertBefore(barMid, infoChips);
  });

  function stopped(action: () => void) {
    return (event: MouseEvent) => {
      event.stopPropagation();
      action();
    };
  }

  let beatTyped = $state<string | null>(null);
  let beatCancelled = false;
</script>

<button
  id="skipIntro"
  class="glassButton"
  style:display={skip ? "block" : "none"}
  onclick={() => ui.skipIntro()}
>
  {skip === "outro" ? "Skip outro (i)" : "Skip intro (i)"}
</button>
<div id="corner" class:clipping={ui.clip?.open} bind:this={ui.els.corner}>
  <a
    id="homeButton"
    class="glassButton homeButton"
    href="./"
    title="Home: the start page"
    onclick={(event) => ui.home(event)}
  >
    <Icon name="home" /><span>Home</span>
  </a>
  <div
    id="details"
    role="group"
    aria-label="Song and player"
    bind:this={ui.els.details}
  >
    {#if !ui.chipsInBar}<SongChip {ui} /><PlayerChip {ui} />{/if}
  </div>
</div>
<div
  id="controls"
  role="toolbar"
  aria-label="Replay controls"
  class:challengeLoaded={ui.challengeLoaded}
  bind:this={ui.els.controls}
>
  <Timeline timeline={ui.timeline} />
  {#if ui.mapTools}<Bookmarks
      bookmarks={ui.mapTools.bookmarks}
      timeline={ui.timeline.element}
    />{/if}
  {#if ui.clip?.open}<ClipRange clip={ui.clip} />{/if}
  {#if ui.inspect?.open}<InspectMarks tool={ui.inspect} />{/if}
  <div id="barRow" class:centered={ui.timeCentered} bind:this={ui.els.barRow}>
    <div id="barLeft" bind:this={ui.els.barLeft}>
      <button
        id="barPrevious"
        class="barButton playlistOnly"
        title="Previous replay (Shift+P)"
        onclick={() => ui.previous()}
      >
        <Icon name="backward-step" />
      </button>
      <button
        id="controlsPause"
        class="barButton playButton {ui.playing ? 'pause' : 'play'}"
        class:waiting={ui.waiting}
        aria-busy={ui.waiting}
        title={ui.waiting
          ? "Loading: plays when ready (space)"
          : "Play / pause (space)"}
        onclick={(event) => {
          event.preventDefault();
          ui.togglePlayback();
        }}
      >
        <span class="bar bar-1"></span><span class="bar bar-2"></span><span
          class="bar bar-3"
        ></span>
      </button>
      <button
        id="barNext"
        class="barButton playlistOnly"
        title="Next replay (Shift+N)"
        onclick={() => ui.next()}
      >
        <Icon name="forward-step" />
      </button>
      <div id="barMid" bind:this={ui.els.barMid}>
        <p id="songTime">
          <span id="songProgress">{ui.progress}</span><span class="timeSep">
            {" / "}
          </span><span id="songDuration">{ui.total}</span><span
            id="songBeat"
            title="Current beat — type a beat to jump there (e.g. 85.5 or 85 2/5)"
            ondragstart={(e) => e.preventDefault()}
          >
            {#if ui.beat}{" · "}<input
                class="songBeatInput"
                type="text"
                inputmode="decimal"
                autocomplete="off"
                spellcheck="false"
                draggable={false}
                ondragstart={(e) => e.preventDefault()}
                aria-label="Current beat"
                value={beatTyped ?? ui.beat}
                onfocus={(e) => {
                  beatCancelled = false;
                  beatTyped = ui.beat;
                  e.currentTarget.select();
                }}
                oninput={(e) => (beatTyped = e.currentTarget.value)}
                onchange={(e) => {
                  const parsed = beatCancelled
                    ? null
                    : parseBeat(e.currentTarget.value);
                  if (parsed !== null) ui.seekBeat(parsed);
                  beatTyped = null;
                }}
                onkeydown={(e) => {
                  if (e.key === "Enter") {
                    e.currentTarget.blur();
                    return;
                  }
                  if (e.key !== "Escape") return;
                  beatCancelled = true;
                  beatTyped = null;
                  e.currentTarget.blur();
                }}
                onblur={() => (beatTyped = null)}
              />{/if}
          </span>
        </p>
        {#if ui.mapTools}<SeekSteps steps={ui.mapTools.seekSteps} />{/if}
      </div>
      <div id="infoChips" bind:this={ui.els.infoChips}>
        <button
          type="button"
          id="backToPreview"
          class="chip backToPreview"
          hidden={!ui.backToPreviewShown}
          title="Back to the map preview, at this time"
          onclick={() => ui.backToPreview()}
        >
          <Icon name="arrow-left" /><span class="chipText">
            <span class="chipTitle">Map preview</span><span class="chipSub">
              Back, at this time
            </span>
          </span>
        </button>
        {#if ui.chipsInBar}<SongChip {ui} /><PlayerChip {ui} />{/if}
        {#if ui.preview}<PreviewChip preview={ui.preview} />{/if}
        {#if ui.leaderboard}<LeaderboardButton
            leaderboard={ui.leaderboard}
          />{/if}
        {#if ui.mapEdit}<MapEditButton edit={ui.mapEdit} />{/if}
      </div>
    </div>
    <div id="barRight" bind:this={ui.els.barRight}>
      <button
        id="hiddenObjects"
        class="barButton pill hiddenObjects"
        type="button"
        hidden={!ui.hiddenText}
        title={ui.hiddenTitle}
        onclick={stopped(() => ui.openHiddenSettings())}
      >
        <Icon name="eye-slash" /><span
          id="hiddenObjectsText"
          class="hiddenObjectsText"
        >
          {ui.hiddenText}
        </span>
      </button>
      <SpeedControl {ui} />
      <VolumeControl {ui} />
      <!-- svelte-ignore a11y_consider_explicit_label -->
      <button
        id="effectsToggle"
        class={[
          "barButton effectsToggle",
          effects && !effects.on && "off",
          effects && effects.next === null && "held",
        ]}
        type="button"
        hidden={!ui.mapTools?.effects.shown}
        aria-pressed={effects ? effects.on : undefined}
        aria-label={effects
          ? `Environment effects: ${effects.label}`
          : undefined}
        title={effects?.title}
        onclick={stopped(() => ui.mapTools?.effects.click())}
      >
        <span class="effectsIcon">
          {#if effects}<Icon
              name={effects.on ? "lightbulb" : "lightbulb-slash"}
            />{/if}
        </span>
      </button>
      {#if ui.clip}<button
          id="clipButton"
          class="barButton"
          class:active={ui.clip.open}
          type="button"
          hidden={!ui.clip.available}
          title="Clip: a WebP or GIF of part of the replay"
          onclick={stopped(() => ui.clip?.toggle())}
        >
          <Icon name="scissors" />
        </button>{/if}
      {#if ui.inspect}<button
          id="inspectButton"
          class="barButton"
          class:active={ui.inspect.open}
          type="button"
          hidden={!ui.inspect.available}
          title="Inspect: every cut against its hitbox, dots for the sabers, a flat view"
          onclick={stopped(() => ui.inspect?.toggle())}
        >
          <Icon name="arrow-pointer" />
        </button>{/if}
      <button
        id="settingsButton"
        class="controlsSettings barButton"
        class:active={ui.settingsOpen}
        title="Settings"
        onclick={stopped(() => ui.toggleSettings())}
      >
        <Icon name="gear" />
      </button>
      <button
        id="follow360Button"
        class={[
          "barButton",
          ui.follow360 && !ui.camera?.view.active && "active",
        ]}
        type="button"
        hidden={!ui.rotationMode}
        title="360° follow camera"
        onclick={stopped(() => ui.toggleFollow360())}
      >
        <span class="follow360Label">360</span>
      </button>
      <button
        class={["povswitch barButton", ui.camera?.view.active && "active"]}
        title={ui.camera?.view.preview
          ? "Player camera (shift+f)"
          : "First person view (shift+f)"}
        onclick={(event) => {
          event.preventDefault();
          ui.camera?.togglePov();
        }}
      >
        <Icon name="vr-cardboard" />
      </button>
      <button
        class="controlsFullscreen barButton"
        class:inFullscreen={ui.fullscreen}
        title={ui.fullscreen ? "Exit fullscreen (f)" : "Enter fullscreen (f)"}
        onclick={() => ui.toggleFullscreen()}
      >
        <Icon name="expand" class="enterFullscreen" /><Icon
          name="compress"
          class="exitFullscreen"
        />
      </button>
      <button
        id="overlayCollapse"
        class="barButton overlayOnly"
        title={collapsed
          ? "Expand the player"
          : "Collapse the player into a small view"}
        onclick={() => ui.toggleOverlay()}
      >
        <Icon name={collapsed ? "maximize" : "minimize"} />
      </button>
      <button
        id="overlayClose"
        class="barButton overlayOnly"
        title="Close the player"
        onclick={() => ui.closeOverlay()}
      >
        <Icon name="xmark" />
      </button>
    </div>
  </div>
</div>
