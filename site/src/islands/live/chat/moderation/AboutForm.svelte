<script lang="ts">
  import { untrack } from "svelte";
  import {
    MAX_ABOUT_LINKS,
    aboutForm,
    type ChannelInfo,
  } from "../../../../app/live/shell/index.ts";
  import type { ChatTools } from "./chat-tools.svelte.ts";

  interface Props {
    tools: ChatTools;
    about: ChannelInfo["about"] | null;
  }

  // The about box's editor, as it opens: its text and links stay while one types.
  let { tools, about }: Props = $props();

  const start = aboutForm(
    untrack(() => about) || { description: "", links: [] },
  );
  let description = $state(start.description);
  const links = $state(start.links.map(([title, url]) => ({ title, url })));
  let error = $state<string | null>(null);
  const stop = (event: KeyboardEvent) => event.stopPropagation();

  function add() {
    if (links.length < MAX_ABOUT_LINKS) links.push({ title: "", url: "" });
  }

  function save() {
    tools.saveAbout(
      description,
      links.map((l) => [l.title, l.url]),
      (text) => (error = text),
    );
  }
</script>

<div class="lcPollForm">
  <textarea
    class="lcInput lcArea lcAboutArea"
    maxlength="2000"
    placeholder="About this stream: what you play, when, the rules… (links work)"
    bind:value={description}
    onkeydown={stop}></textarea>
  <div class="lcSec">Links</div>
  <div class="lcAboutEdit">
    {#each links as link, k (k)}
      <div class="lcInputRow">
        <input
          class="lcInput"
          placeholder="Title"
          maxlength="50"
          bind:value={link.title}
          onkeydown={stop}
        />
        <input
          class="lcInput"
          placeholder="https://…"
          bind:value={link.url}
          onkeydown={stop}
        />
        <button
          type="button"
          class="lcLink"
          title="Remove the link"
          onclick={() => links.splice(k, 1)}
        >
          ✕
        </button>
      </div>
    {/each}
  </div>
  <button type="button" class="lcLink" onclick={add}>Add a link</button>
  <div class="lcErr" hidden={!error}>{error ?? ""}</div>
  <div class="lcRow">
    <button type="button" class="lcBtn" onclick={save}>Save</button>
    <button type="button" class="lcLink" onclick={() => tools.cancelAbout()}>
      Cancel
    </button>
  </div>
</div>
