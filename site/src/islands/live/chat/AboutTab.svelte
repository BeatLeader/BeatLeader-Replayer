<script lang="ts">
  import AboutForm from "./moderation/AboutForm.svelte";
  import Pieces from "./Pieces.svelte";
  import type { ChatPanel } from "./chat-panel.svelte.ts";

  interface Props {
    panel: ChatPanel;
  }

  // PROTOCOL 2.9: the channel's about box, plain text with its URLs linked; the streamer edits it here.
  let { panel }: Props = $props();

  const about = $derived(panel.about);
</script>

<div class="lcAbout" hidden={panel.tab !== "about"}>
  {#if panel.tools.editingAbout}
    <AboutForm
      tools={panel.tools}
      about={panel.model.info && panel.model.info.about}
    />
  {:else if about}
    <div class="lcAboutText">
      <Pieces pieces={about.description} />{#if about.empty}<span
          class="lcNone"
        >
          No description yet.
        </span>{/if}
    </div>
    {#if about.links.length}
      <div class="lcAboutLinks">
        {#each about.links as [title, url], k (k)}<a
            class="lcAboutLink"
            href={url}
            target="_blank"
            rel="noopener noreferrer nofollow"
            title={url}
          >
            {title}
          </a>{/each}
      </div>
    {/if}
    {#if about.canEdit}<button
        type="button"
        class="lcBtn"
        onclick={() => panel.editAbout()}
      >
        Edit
      </button>{/if}
  {/if}
</div>
