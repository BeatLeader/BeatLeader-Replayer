<script lang="ts">
  import type { LiveUi } from "./live-ui.svelte.ts";

  interface Props {
    ui: LiveUi;
  }

  let { ui }: Props = $props();

  // the page's live classes while the view shows (ui.css: the menu has no song)
  $effect(() => {
    const root = document.documentElement;
    root.classList.add("live");
    return () => root.classList.remove("live", "liveMenu");
  });
  $effect(() => {
    document.documentElement.classList.toggle("liveMenu", ui.menu);
  });
</script>

<div id="liveCard" class="liveCard glass" hidden={!ui.card}>
  {#if ui.card}
    {#if ui.card.avatar}<img
        class="liveAvatar"
        src={ui.card.avatar}
        alt=""
      />{/if}
    <div class="liveCardTitle">{ui.card.title}</div>
    {#if ui.card.text}<div class="liveCardText">{ui.card.text}</div>{/if}
    {#if ui.card.login || ui.card.profile}
      <div class="liveCardRow">
        {#if ui.card.login}<a
            class="glassButton"
            href={ui.card.login}
            target="_blank"
            rel="noopener"
          >
            Log in
          </a>{/if}{#if ui.card.profile}<a
            class="glassButton"
            href={ui.card.profile}
            target="_blank"
            rel="noopener"
          >
            Profile
          </a>{/if}
      </div>
    {/if}
  {/if}
</div>
