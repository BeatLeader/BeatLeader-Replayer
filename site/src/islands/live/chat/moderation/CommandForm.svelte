<script lang="ts">
  import { untrack } from "svelte";
  import {
    ROLES,
    commandFormOf,
    type Json,
  } from "../../../../app/live/shell/index.ts";
  import type { ChatTools } from "./chat-tools.svelte.ts";

  interface Props {
    tools: ChatTools;
    command: Json;
  }

  // A command's editor (a new one: the name free), kept while one types across the drawer's redraws.
  let { tools, command }: Props = $props();

  const start = commandFormOf(untrack(() => command));
  const form = $state(start.form);
  let error = $state<string | null>(null);
  const stop = (event: KeyboardEvent) => event.stopPropagation();
</script>

<div class="lcPollForm">
  <input
    class="lcInput"
    placeholder="!name"
    maxlength="25"
    disabled={start.locked}
    bind:value={form.name}
    onkeydown={stop}
  />
  <select class="lcInput" bind:value={form.kind}>
    <option value="text">Text: the bot replies</option><option value="streamer">
      Streamer's: my software answers
    </option>
  </select>
  <textarea
    class="lcInput lcArea"
    placeholder={"The reply: {user} the one who asked, {args}, {song}, {link}"}
    maxlength="400"
    hidden={form.kind !== "text"}
    bind:value={form.response}
    onkeydown={stop}></textarea>
  <input
    class="lcInput"
    placeholder="What it does (the dropdown shows it)"
    maxlength="100"
    bind:value={form.description}
    onkeydown={stop}
  />
  <input
    class="lcInput"
    placeholder="Usage, e.g. !beast [on|off]"
    maxlength="100"
    bind:value={form.usage}
    onkeydown={stop}
  />
  <input
    class="lcInput"
    placeholder="Aliases, e.g. !dc !disc"
    maxlength="140"
    bind:value={form.aliases}
    onkeydown={stop}
  />
  <select class="lcInput" bind:value={form.minRole}>
    {#each ROLES as [value, label] (value)}<option {value}>
        {label}
      </option>{/each}
  </select>
  <input
    class="lcInput"
    type="number"
    placeholder="Cooldown (s)"
    maxlength="4"
    value={form.cooldown}
    oninput={(event) => (form.cooldown = event.currentTarget.value)}
    onkeydown={stop}
  />
  <div class="lcErr" hidden={!error}>{error ?? ""}</div>
  <div class="lcRow">
    <button
      type="button"
      class="lcBtn"
      onclick={() => tools.saveCommand({ ...form }, (text) => (error = text))}
    >
      Save
    </button>
    <button type="button" class="lcLink" onclick={() => tools.cancelEdit()}>
      Cancel
    </button>
  </div>
</div>
