<script lang="ts">
  import {
    BOT_AVATAR,
    type MessageRow,
  } from "../../../app/live/shell/index.ts";
  import Pieces from "./Pieces.svelte";
  import type { ChatPanel } from "./chat-panel.svelte.ts";

  interface Props {
    panel: ChatPanel;
    row: MessageRow;
  }

  // PROTOCOL 2.1's highlights: a reply to the viewer, else a mention of the viewer.
  let { panel, row }: Props = $props();

  const acted = (run: (button: HTMLElement) => void) => (event: MouseEvent) => {
    event.stopPropagation();
    run(event.currentTarget as HTMLElement);
  };
  const a = $derived(row.actions);
</script>

<div
  class={[
    "lcMsg",
    row.mine && "me",
    row.replyToYou && "replyMe",
    row.mention && "mention",
    row.bot && "bot",
  ]}
  data-id={row.id}
>
  {#if row.reply}<div class="lcReply">
      {#if row.reply.toYou}<span class="lcReplyTag">↩ to you</span>{/if}{row
        .reply.text}
    </div>{:else if row.mentionTag}<div class="lcReply lcMentionTag">
      @ mentions you
    </div>{/if}{#if row.time}<span class="lcTime">
      {row.time}
    </span>{/if}{#if row.bot}<img
      class="lcBotAvatar"
      src={BOT_AVATAR}
      alt=""
    /><span class="lcRole bot">BOT</span>{/if}{#if row.badge}<span
      class="lcRole {row.badge.class}"
    >
      {row.badge.label}
    </span>{/if}{#if row.supporter}<span class="lcRole sup">♥</span>{/if}<button
    type="button"
    class="lcUser {row.nameClass}"
    onclick={row.bot
      ? undefined
      : (event) => panel.userMenu(row, event.currentTarget, event)}
  >
    {row.name}
  </button>{" "}<span class="lcText">
    <Pieces pieces={row.pieces} />
  </span>{#if a.reply || a.pin || a.delete || a.punish}<div class="lcActions">
      {#if a.reply}<button
          type="button"
          class="lcAct"
          onclick={acted(() => panel.composer.reply(row))}
        >
          Reply
        </button>{/if}
      {#if a.pin}<button
          type="button"
          class="lcAct"
          onclick={acted(() => panel.mod("pin", { messageId: row.id }))}
        >
          Pin
        </button>{/if}
      {#if a.delete}<button
          type="button"
          class="lcAct warn"
          onclick={acted(() =>
            panel.mod("deleteMessage", { messageId: row.id }),
          )}
        >
          Delete
        </button>{/if}
      {#if a.punish}<button
          type="button"
          class="lcAct warn"
          onclick={acted((button) => panel.timeoutMenu(row, button))}
        >
          Timeout ▾
        </button><button
          type="button"
          class="lcAct warn"
          onclick={acted(() => panel.mod("ban", { userId: row.user.id }))}
        >
          Ban
        </button>{/if}
    </div>{/if}
</div>
