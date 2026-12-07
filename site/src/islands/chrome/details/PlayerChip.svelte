<script lang="ts">
  import PlayerCard from "./PlayerCard.svelte";
  import { chipEvents } from "./chip-events.ts";
  import type { ChromeView } from "../view.svelte.ts";

  interface Props {
    ui: ChromeView;
  }

  let { ui }: Props = $props();

  const info = $derived(ui.info);
  const player = $derived(info.shownPlayer);
  const country = $derived(player?.country);
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<div
  id="playerChip"
  class="chip"
  class:empty={ui.mounted && !player}
  class:open={ui.openChip === "playerChip"}
  tabindex="0"
  aria-haspopup="true"
  bind:this={info.chips.playerChip}
  {@attach chipEvents(ui, "playerChip")}
>
  <img
    id="playerAvatar"
    class="chipImage round"
    alt=""
    src={player?.avatar}
    style:visibility={info.avatarFailed ? "hidden" : undefined}
    onerror={() => (info.avatarFailed = true)}
  />
  <span class="chipText">
    <span id="playerName" class="chipTitle">{player?.name ?? ""}</span><span
      class="chipSub"
    >
      <img
        id="playerCountry"
        class="flag"
        alt=""
        src={country ? `assets/flags/${country.toLowerCase()}.png` : undefined}
        title={country || undefined}
      /><span id="playerSub">{info.playerSub}</span>
    </span>
  </span>
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div id="playerCard" class="card">
    <div
      class="cardInner"
      id="playerCardBody"
      onclick={(event) => info.cardClick(event)}
    >
      {#if info.cards.playerChip && player}<PlayerCard {info} {player} />{/if}
    </div>
  </div>
</div>
