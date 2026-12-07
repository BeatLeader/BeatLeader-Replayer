<script lang="ts">
  import type { LiveUi } from "./live-ui.svelte.ts";

  interface Props {
    ui: LiveUi;
  }

  let { ui }: Props = $props();
</script>

<div
  id="liveUpNext"
  class="liveUpNext glass"
  hidden={!ui.upNext}
  aria-live="polite"
>
  {#if ui.upNext}
    {@const card = ui.upNext}
    <img class="liveUpCover" alt="" src={card.cover} />
    <div class="liveUpBody">
      <div class="liveUpHead">
        <span class="liveUpLabel">{card.label}</span>{#if card.when}<span
            class="liveUpWhen"
          >
            {card.when}
          </span>{/if}
      </div>
      <div class="liveUpTitle">{card.title}</div>
      <div class="liveUpMeta">
        {#each card.chips as chip, k (k)}<span class="liveUpDiff">
            {chip}
          </span>{/each}<span class="liveUpBy">{card.by}</span>
      </div>
      {#if card.requestedBy}<div class="liveUpReq">
          <img class="liveUpAvatar" src={card.requestedBy.avatar} alt="" />{card
            .requestedBy.text}
        </div>{/if}
    </div>
  {/if}
</div>
