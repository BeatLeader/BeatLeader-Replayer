<script lang="ts">
  import {
    EMOTE_TYPES,
    type ToolsView,
  } from "../../../../app/live/shell/index.ts";
  import type { ChatTools } from "./chat-tools.svelte.ts";

  interface Props {
    tools: ChatTools;
    emotes: NonNullable<ToolsView["emotes"]>;
  }

  // The emote upload: the chosen file and code stay across the drawer's redraws.
  let { tools, emotes }: Props = $props();

  let code = $state("");
  let where = $state("channel");
  let files = $state<FileList | null>(null);
  const stop = (event: KeyboardEvent) => event.stopPropagation();
</script>

<div class="lcPollForm">
  <input
    class="lcInput"
    placeholder="Code, e.g. blHype"
    maxlength="25"
    bind:value={code}
    onkeydown={stop}
  />
  <input class="lcFile" type="file" accept={EMOTE_TYPES.join(",")} bind:files />
  {#if emotes.admin}
    <select class="lcInput" bind:value={where}>
      <option value="channel">{emotes.channelLabel}</option><option
        value="global"
      >
        BeatLeader (global)
      </option>
    </select>
  {/if}
  <div class="lcNone">
    PNG, GIF or WebP up to 256 KB; square, 112 × 112 looks best.
  </div>
  <button
    type="button"
    class="lcBtn"
    disabled={emotes.busy}
    onclick={() =>
      tools.upload(
        code.trim(),
        files && files[0] ? files[0] : null,
        emotes.admin && where === "global",
      )}
  >
    {emotes.uploadLabel}
  </button>
</div>
