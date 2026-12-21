<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import SongCard from "./SongCard.svelte";
  import { chipEvents } from "./chip-events.ts";
  import type { ChromeView } from "../view.svelte.ts";

  interface Props {
    ui: ChromeView;
  }

  let { ui }: Props = $props();

  const info = $derived(ui.info);
  const song = $derived(info.song);
  const mode = $derived(info.mode && info.mode !== "Standard" ? info.mode : "");
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<div
  id="songChip"
  class="chip"
  class:empty={ui.mounted && !song.name}
  class:open={ui.openChip === "songChip"}
  tabindex="0"
  aria-haspopup="true"
  bind:this={info.chips.songChip}
  {@attach chipEvents(ui, "songChip")}
>
  {#if song.cover}<img
      id="songImage"
      class="chipImage"
      alt=""
      src={song.cover}
    />{:else}<span class="chipImage"></span>{/if}
  <span class="chipText">
    <span class="chipTitle">
      <span id="songName">{song.name ?? ""}</span><span
        id="songSubTitle"
        class="chipSubTitle"
      >
        {song.subName ?? ""}
      </span>
    </span><span class="chipSub">
      <span
        id="songDifficulty"
        class="diffBadge"
        style:background-color={info.difficultyColor ?? undefined}
      >
        {info.difficultyBadge}
      </span><span id="songMode" class="modeBadge">{mode}</span><span
        id="songSubName"
      >
        {song.author ?? ""}
      </span><span
        id="songMapper"
        class="chipMapper"
        title={song.mapper ? `Mapped by ${song.mapper}` : undefined}
      >
        {#if song.mapper}<Icon name="pen" /><span>{song.mapper}</span>{/if}
      </span>
    </span>
  </span>
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div id="songCard" class="card">
    <div
      class="cardInner"
      id="songCardBody"
      onclick={(event) => info.cardClick(event)}
    >
      {#if info.cards.songChip}<SongCard {info} />{/if}
    </div>
  </div>
</div>
