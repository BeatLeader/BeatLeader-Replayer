<script lang="ts">
  import type { Tab } from "../../../app/live/shell/index.ts";
  import AboutTab from "./AboutTab.svelte";
  import Composer from "./Composer.svelte";
  import MessageRow from "./MessageRow.svelte";
  import Pieces from "./Pieces.svelte";
  import PollCard from "./PollCard.svelte";
  import QueueTab from "./queue/QueueTab.svelte";
  import type { ChatPanel } from "./chat-panel.svelte.ts";

  interface Props {
    panel: ChatPanel;
  }

  let { panel }: Props = $props();

  // the page's class while the chat shows (ui.css makes room for it)
  $effect(() => {
    document.documentElement.classList.toggle("liveChatOpen", !panel.hidden);
  });
  $effect(
    () => () => document.documentElement.classList.remove("liveChatOpen"),
  );
</script>

<svelte:document
  onclick={(event) => panel.documentClick(event)}
  onkeydown={(event) => panel.hotkey(event)}
/>

<aside
  id="liveChat"
  class="liveChat glass"
  aria-label="Live chat"
  hidden={panel.hidden}
>
  <div class="lcHead">
    <img class="lcAvatar" alt="" src={panel.avatar || undefined} />
    <div class="lcWho">
      <div class="lcName">{panel.head?.name ?? ""}</div>
      <div class="lcSub">{panel.head?.sub ?? ""}</div>
    </div>
    <span class="lcSpacer"></span>
    <button
      type="button"
      class={["lcIcon", panel.moderation.open && "on"]}
      title="Moderation"
      hidden={!panel.head?.moderator}
      onclick={() => panel.moderation.toggle()}
    >
      ⚙
    </button>
    <button
      type="button"
      class="lcIcon"
      title="Hide the chat"
      onclick={() => panel.setHidden(true)}
    >
      ✕
    </button>
  </div>
  <div class="lcTabs" role="tablist" hidden={!panel.tabs?.shown}>
    {@render tab("chat", "Chat", true)}
    {@render tab("queue", panel.tabs?.queue ?? "Queue", !!panel.tabs?.queue)}
    {@render tab("about", "About", !!panel.tabs?.about)}
  </div>
  <div class="lcView" hidden={panel.tab !== "chat"}>
    <div class="lcModes">
      {#each panel.modes as mode, k (k)}<span class="lcMode">
          {mode}
        </span>{/each}
    </div>
    <div class="lcPinned" hidden={!panel.pinned}>
      {#if panel.pinned}<span class="lcBy">📌 Pinned</span><span
          class="lcPinnedUser"
        >
          {panel.pinned.user}
        </span><span class="lcPinnedText">
          <Pieces pieces={panel.pinned.pieces} />
        </span>{#if panel.pinned.unpin}<button
            type="button"
            class="lcLink"
            onclick={() => panel.mod("unpin")}
          >
            Unpin
          </button>{/if}{/if}
    </div>
    <PollCard {panel} />
    <div
      class="lcList"
      role="log"
      bind:this={panel.listEl}
      onscroll={() => panel.listScrolled()}
    >
      {#each panel.list?.rows ?? [] as row (row.id)}<MessageRow
          {panel}
          {row}
        />{:else}{#if panel.list}<div class="lcEmpty">
            {panel.list.empty}
          </div>{/if}{/each}
    </div>
    <button
      type="button"
      class="lcNew"
      hidden={!panel.list?.newBar}
      onclick={() => panel.newBarClicked()}
    >
      {panel.list?.newBar ?? ""}
    </button>
    <Composer composer={panel.composer} />
  </div>
  <QueueTab {panel} queue={panel.queue} />
  <AboutTab {panel} />
</aside>

{#snippet tab(name: Tab, label: string, shown: boolean)}
  <button
    type="button"
    class={["lcTab", panel.tab === name && "active"]}
    role="tab"
    aria-selected={panel.tab === name}
    hidden={!shown}
    onclick={() => panel.showTab(name)}
  >
    {label}
  </button>
{/snippet}
