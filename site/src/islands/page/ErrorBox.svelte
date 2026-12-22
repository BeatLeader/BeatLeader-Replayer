<script lang="ts">
  import type { PageView } from "./page-view.svelte.ts";
  import { classicPlayerUrl } from "./classic.ts";

  interface Props {
    view: PageView;
  }

  let { view }: Props = $props();
  const error = $derived(view.error);
  const title = $derived(
    error?.kind === "crash" ? error.heading : (error?.text ?? ""),
  );
  const classic = $derived(error && classicPlayerUrl(location.href));
</script>

{#if error}
  <div class="errorCard" role="alert">
    <p class="errorTitle">{title}</p>
    {#if error.kind === "crash"}
      <pre class="errorDetail">{error.message}</pre>
    {/if}
    <div class="errorActions">
      {#if error.kind === "crash"}
        <button class="errorButton primary" onclick={error.reload}>
          Reload
        </button>
        {#if error.withoutVivify}
          <button class="errorButton" onclick={error.withoutVivify}>
            Play on without Vivify
          </button>
        {/if}
      {:else if error.kind === "preview"}
        <button class="errorButton primary" onclick={error.back}>
          Start page
        </button>
      {/if}
      <a
        class={["errorButton", error.kind === "message" && "primary"]}
        href={classic}
      >
        Open in Classic Player
      </a>
    </div>
  </div>
{/if}
