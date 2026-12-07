<script lang="ts">
  import type { QueueItemView } from "../../../../app/live/shell/index.ts";
  import type { QueueTab } from "./queue-tab.svelte.ts";

  interface Props {
    queue: QueueTab;
    item: QueueItemView;
  }

  let { queue, item }: Props = $props();
</script>

<div
  class={[
    "lcReq",
    item.playing && "playing",
    item.past && "past",
    item.next && "next",
  ]}
>
  <img class="lcReqCover" src={item.cover} alt="" loading="lazy" />
  <div class="lcReqBody">
    <div class="lcReqTitle">
      {#if item.position !== null}<span class="lcReqPos">
          {item.position}
        </span>{/if}<a
        class="lcReqSong"
        href={item.link}
        target="_blank"
        rel="noopener noreferrer"
      >
        {item.song}
      </a>{#if item.sub !== null}<span class="lcReqSub">
          {" " + item.sub}
        </span>{/if}
    </div>
    <div class="lcReqMeta">
      {#each item.chips as chip, k (k)}<span
          class={chip.kind ? `lcChip ${chip.kind}` : "lcChip"}
        >
          {chip.text}
        </span>{/each}<span class="lcReqBy">{item.by}</span>
    </div>
    <div class="lcReqBy">
      {#if item.requester}<img
          class="lcReqAvatar"
          src={item.requester.avatar}
          alt=""
        />{item.requester.name}{:else}Added by a moderator{/if}
    </div>
    {#if item.note !== null}<div class="lcReqNote">{item.note}</div>{/if}
  </div>
  {#if item.more}
    <button
      type="button"
      class="lcIcon lcReqMore"
      title="Request actions"
      onclick={(event) => {
        event.stopPropagation();
        queue.menu(item, event.currentTarget);
      }}
    >
      ⋯
    </button>
  {:else if item.oops}
    <button
      type="button"
      class="lcLink"
      title="Remove your latest request (!oops)"
      onclick={() => queue.oops()}
    >
      Remove
    </button>
  {/if}
</div>
