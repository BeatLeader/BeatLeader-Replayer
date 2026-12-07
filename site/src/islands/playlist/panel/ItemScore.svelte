<script lang="ts">
  import type { ScoreView } from "./types.ts";

  interface Props {
    score: ScoreView;
  }

  let { score }: Props = $props();
</script>

<span class="playlistItemPlayer">
  {#if score.player}{#if score.player.avatar !== null}<img
        class="playlistItemAvatar"
        src={score.player.avatar}
        alt=""
        draggable="false"
      />{/if}<span class="playlistItemPlayerName">
      {score.player.name}
    </span>{/if}{#if score.endType}<span class="playlistItemEndType">
      {score.endType}
    </span>{/if}<span class="playlistItemStats">
    {#if score.accuracy}<span>{score.accuracy}</span>{/if}{#if score.pp}<span
        class="playlistItemPp"
      >
        {score.pp}
      </span>{/if}
  </span>
</span>
