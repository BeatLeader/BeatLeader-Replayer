<script lang="ts">
  import ConfirmButton from "./ConfirmButton.svelte";
  import type { ChatPanel } from "./chat-panel.svelte.ts";

  interface Props {
    panel: ChatPanel;
  }

  // The poll or the quiz (PROTOCOL 2.4: hideVotes hides the counts while voting); moderators end, reveal or cancel it.
  let { panel }: Props = $props();

  const p = $derived(panel.poll.view);
  const endPoll = (cancel: boolean) =>
    panel.mod(
      "endPoll",
      cancel ? { pollId: p!.id, cancel: true } : { pollId: p!.id },
    );
</script>

<div
  class={["lcPoll", p?.quiz && "quiz", p?.collapsed && "collapsed"]}
  hidden={!p}
>
  {#if p}
    <button
      type="button"
      class="lcQ"
      title={p.quiz
        ? undefined
        : p.collapsed
          ? "Show the poll"
          : "Collapse the poll"}
      aria-expanded={!p.collapsed}
      onclick={() => panel.poll.toggle()}
    >
      {#if p.quiz}<span class="lcQuizTag">QUIZ</span>{" " +
          p.question}{:else}{p.question}{/if}<span class="lcQSub">{p.sub}</span>
    </button>
    {#if p.collapsed}
      <div class="lcPollFoot">{p.line}</div>
    {:else}
      {#each p.options as o, k (k)}
        <button
          type="button"
          class={[
            "lcOpt",
            o.mine && "mine",
            o.win && "win",
            o.right && "right",
            o.wrong && "wrong",
          ]}
          disabled={!o.enabled}
          onclick={() => panel.poll.vote(o.id)}
        >
          <span
            class="lcFill"
            style:width={o.fill === null ? null : `${o.fill}%`}
          ></span><span class="lcOptText">{o.text}</span><span class="lcPct">
            {o.count}
          </span>
        </button>
      {/each}
      {#if p.winners !== null}<div class="lcWinners">
          <span class="lcWinLabel">First right: </span>{p.winners}
        </div>{/if}
      {#if p.result}<div
          class={["lcQuizResult", p.result.right ? "right" : "wrong"]}
        >
          {p.result.text}
        </div>{/if}
      <div class="lcPollFoot">
        {p.foot}{#if !p.quiz && p.endNow}{" "}<button
            type="button"
            class="lcLink"
            onclick={() => endPoll(false)}
          >
            End now
          </button>{/if}{#if !p.quiz && p.cancel}{" "}<button
            type="button"
            class="lcLink"
            onclick={() => endPoll(true)}
          >
            Cancel
          </button>{/if}
      </div>
      {#if p.quiz}
        <div class="lcPollActs">
          {#if p.boardLink}<button
              type="button"
              class="lcLink"
              onclick={() => panel.poll.toggleBoard()}
            >
              {p.boardLink}
            </button>{/if}
          {#if p.closeVoting}<button
              type="button"
              class="lcLink"
              onclick={() => endPoll(false)}
            >
              Close voting
            </button>{/if}
          {#if p.reveal}<button
              type="button"
              class="lcLink"
              onclick={(event) =>
                panel.poll.revealMenu(event.currentTarget, event)}
            >
              Reveal…
            </button>{/if}
          {#if p.cancel}<button
              type="button"
              class="lcLink"
              onclick={() => endPoll(true)}
            >
              Cancel
            </button>{/if}
        </div>
        {#if p.board}
          <div class="lcBoard">
            <div class="lcSec">Quiz leaderboard</div>
            {#if p.board.rows === null}
              <div class="lcNone">Loading…</div>
            {:else}
              {#if !p.board.rows.length}<div class="lcNone">
                  No points yet: the first right guess scores.
                </div>{/if}
              {#each p.board.rows as r, k (k)}
                <div class={["lcBoardRow", r.me && "me"]}>
                  <span class="lcRank">{r.rank}</span><span
                    class="lcPersonName"
                  >
                    {r.name}
                  </span><span class="lcPersonWhat">{r.what}</span>
                </div>
              {/each}
              {#if p.board.you}<div class="lcBoardRow me">
                  {p.board.you}
                </div>{/if}
              {#if p.board.reset}<ConfirmButton
                  class="lcLink warn"
                  label="Reset the leaderboard"
                  sure="Reset everyone’s points?"
                  onsure={() => panel.poll.resetBoard()}
                />{/if}
            {/if}
          </div>
        {/if}
      {/if}
    {/if}
  {/if}
</div>
