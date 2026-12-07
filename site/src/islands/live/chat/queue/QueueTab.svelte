<script lang="ts">
  import {
    DIFFICULTIES,
    difficultyOption,
  } from "../../../../app/live/shell/index.ts";
  import ConfirmButton from "../ConfirmButton.svelte";
  import QueueItem from "./QueueItem.svelte";
  import type { ChatPanel } from "../chat-panel.svelte.ts";
  import type { QueueTab } from "./queue-tab.svelte.ts";

  interface Props {
    panel: ChatPanel;
    queue: QueueTab;
  }

  let { panel, queue }: Props = $props();

  const v = $derived(queue.view);
</script>

<div class="lcQueueView" hidden={panel.tab !== "queue"}>
  {#if v}
    <div class="lcQueueList">
      <div class="lcQueueHead">
        <span class={["lcQueueState", v.open ? "open" : "closed"]}>
          {v.open ? "Open" : "Closed"}
        </span>
        {#if v.summary}<span class="lcQueueSum">{v.summary}</span>{/if}
        <span class="lcSpacer"></span>
        {#if v.toggle}
          <button
            type="button"
            class="lcLink"
            onclick={() => queue.toggleOpen()}
          >
            {v.toggle.label}
          </button>
          <ConfirmButton
            class="lcLink warn"
            label="Clear"
            sure="Clear the queue?"
            disabled={!v.canClear}
            onsure={() => queue.clear()}
          />
        {/if}
      </div>
      {#if v.rules}<div class="lcQueueRules">{v.rules}</div>{/if}
      {#if v.loading}
        <div class="lcNone">Loading the queue…</div>
      {:else}
        {#if v.playing}
          <div class="lcSec">Playing now</div>
          <QueueItem {queue} item={v.playing} />
        {/if}
        <div class="lcSec">Waiting</div>
        {#if v.empty}<div class="lcNone">{v.empty}</div>{/if}
        {#each v.items as item, k (k)}<QueueItem {queue} {item} />{/each}
        {#if v.history}
          <button
            type="button"
            class="lcSecBtn"
            onclick={() => queue.toggleHistory()}
          >
            {v.history.label}
          </button>
          {#each v.history.items as item, k (k)}<QueueItem
              {queue}
              {item}
            />{/each}
        {/if}
      {/if}
    </div>
    <div class="lcQueueBox">
      {#if v.note}<div class={v.note.bad ? "lcErr" : "lcOk"}>
          {v.note.text}
        </div>{/if}
      {#if v.requestBox.kind === "login"}
        <div class="lcLogin">Log in on BeatLeader to request maps.</div>
      {:else if v.requestBox.kind === "closed"}
        <div class="lcLogin">{v.requestBox.text}</div>
      {:else}
        <div class="lcInputRow">
          <input
            class="lcInput"
            placeholder="BeatSaver key or link"
            maxlength="200"
            aria-label="BeatSaver key or link"
            bind:value={queue.key}
            onkeydown={(event) => queue.keydown(event)}
          />
          <select
            class="lcInput lcDiff"
            aria-label="Difficulty"
            bind:value={queue.difficulty}
            onkeydown={(event) => queue.keydown(event)}
          >
            {#each DIFFICULTIES as difficulty (difficulty)}<option
                value={difficulty}
              >
                {difficultyOption(difficulty)}
              </option>{/each}
          </select>
          <button
            type="button"
            class="lcSend"
            disabled={queue.sending}
            onclick={() => queue.request()}
          >
            Request
          </button>
        </div>
      {/if}
    </div>
  {/if}
</div>
