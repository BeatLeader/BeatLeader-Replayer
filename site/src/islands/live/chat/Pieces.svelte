<script lang="ts">
  import type { Piece } from "../../../app/live/shell/index.ts";

  interface Props {
    pieces: Piece[];
  }

  // A text in pieces: mentions, emotes, a command's word and http(s) links as links.
  let { pieces }: Props = $props();
</script>

{#each pieces as piece, k (k)}{#if "text" in piece}{piece.text}{:else if "link" in piece}<a
      class="lcUrl"
      href={piece.link}
      target="_blank"
      rel="noopener noreferrer nofollow ugc"
    >
      {piece.link}
    </a>{:else if "mention" in piece}<span
      class={piece.me ? "lcAt lcAtMe" : "lcAt"}
    >
      @{piece.mention}
    </span>{:else if "emote" in piece}<img
      class="lcEmote"
      src={piece.emote.url}
      alt={piece.emote.code}
      title={piece.emote.code}
      loading="lazy"
      decoding="async"
      draggable="false"
    />{:else}<span class="lcCmd">{piece.command}</span>{/if}{/each}
