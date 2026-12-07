<script lang="ts">
  import {
    POLL_DURATIONS,
    POLL_REVEALS,
    pollFields,
  } from "../../../../app/live/shell/index.ts";
  import type { ChatPanel } from "../chat-panel.svelte.ts";

  interface Props {
    panel: ChatPanel;
  }

  // A new poll; with the server's quizzes: Poll / Quiz, the right option (none: chosen at the reveal), hidden votes, an
  // automatic reveal.
  let { panel }: Props = $props();

  const quizzes = $derived(panel.model.has("quiz"));
  const name = `lcCorrect${Date.now()}`;
  let kind = $state<"poll" | "quiz">("poll");
  let question = $state("");
  const options = $state(["", "", "", "", ""]);
  let right = $state<number | null>(null);
  let duration = $state("60");
  let hideVotes = $state(true);
  let reveal = $state("10");
  const quiz = $derived(kind === "quiz");
  const stop = (event: KeyboardEvent) => event.stopPropagation();

  function start() {
    panel.moderation.createPoll(
      pollFields(
        {
          quiz,
          question,
          options: options.map((text, k) => [text, right === k]),
          duration,
          hideVotes,
          reveal,
        },
        panel.socket.serverNow(),
      ),
    );
  }
</script>

<div class="lcPollForm">
  {#if quizzes}
    <div class="lcSeg">
      <button
        type="button"
        class={["lcSegBtn", kind === "poll" && "active"]}
        onclick={() => (kind = "poll")}
      >
        Poll
      </button>
      <button
        type="button"
        class={["lcSegBtn", kind === "quiz" && "active"]}
        onclick={() => (kind = "quiz")}
      >
        Quiz
      </button>
    </div>
  {/if}
  <input
    class="lcInput"
    placeholder={quiz
      ? "Question (e.g. Who is the AI playing as?)"
      : "Question"}
    maxlength="120"
    bind:value={question}
    onkeydown={stop}
  />
  {#each options as _, k (k)}
    <label class="lcOptRow">
      <input
        type="radio"
        {name}
        value={k}
        title="The right answer"
        hidden={!quiz}
        bind:group={right}
      /><input
        class="lcInput"
        placeholder="Option {k + 1}{k > 1 ? ' (optional)' : ''}"
        maxlength="50"
        bind:value={options[k]}
        onkeydown={stop}
      />
    </label>
  {/each}
  <select class="lcInput" bind:value={duration} onkeydown={stop}>
    {#each POLL_DURATIONS as [value, label] (value)}<option
        value={String(value)}
      >
        {label}
      </option>{/each}
  </select>
  <label class="lcRow" hidden={!quiz}>
    Hide the votes while voting<input
      type="checkbox"
      bind:checked={hideVotes}
    />
  </label>
  <select class="lcInput" hidden={!quiz} bind:value={reveal} onkeydown={stop}>
    {#each POLL_REVEALS as [value, label] (value)}<option value={String(value)}>
        {label}
      </option>{/each}
  </select>
  <button type="button" class="lcBtn" onclick={start}>
    {quiz ? "Start the quiz" : "Start the poll"}
  </button>
</div>
