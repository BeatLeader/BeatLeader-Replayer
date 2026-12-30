<script lang="ts">
  import type { Cut } from "../../app/anticheat/cuts.ts";
  import { arrowTurn } from "./format.ts";

  interface Props {
    cut: Cut;
  }

  let { cut }: Props = $props();

  const note = $derived(cut.note);
  const turn = $derived(note ? arrowTurn(note.direction) : null);
</script>

<svg
  class={[
    "inspectGlyph",
    note?.kind === "bomb" || !note ? "bomb" : note.color ? "right" : "left",
  ]}
  viewBox="0 0 20 20"
  aria-hidden="true"
>
  {#if note?.kind === "bomb"}
    <circle cx="10" cy="10" r="7" />
  {:else if note?.kind === "link"}
    <rect x="2" y="7" width="16" height="6" rx="1.5" />
  {:else}
    <rect x="1.5" y="1.5" width="17" height="17" rx="3.5" />
    {#if turn === null}
      <circle class="inspectArrow" cx="10" cy="10" r="3" />
    {:else}
      <path
        class="inspectArrow"
        d="M4.5 4.5h11L10 9.5z"
        transform="rotate({turn + 180} 10 10)"
      />
    {/if}
  {/if}
</svg>
