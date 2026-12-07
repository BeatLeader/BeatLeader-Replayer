<script lang="ts">
  import type { PageView } from "./page-view.svelte.ts";

  interface Props {
    view: PageView;
  }

  let { view }: Props = $props();
  const error = $derived(view.error);
  const CRASH =
    "max-width: min(760px, 100%); display: flex; flex-direction: column; gap: 12px; align-items: center";
  const MESSAGE =
    "margin: 0; max-height: 40vh; overflow: auto; white-space: pre-wrap; word-break: break-word; text-align: left; font-size: 12px; opacity: 0.85";
  const BUTTONS =
    "display: flex; gap: 8px; flex-wrap: wrap; justify-content: center";
  const PREVIEW =
    "display: flex; flex-direction: column; gap: 12px; align-items: center";
</script>

<!-- the '\n's keep the box's textContent readable; the flex layout ignores them -->
<!-- prettier-ignore -->
{#if error?.kind === 'message'}{error.text}{:else if error?.kind === 'crash'}<div style={CRASH}><div>{error.heading}</div>{'\n'}<pre style={MESSAGE}>{error.message}</pre>{'\n'}<div style={BUTTONS}><button onclick={error.reload}>Reload</button>{#if error.withoutVivify}{' '}<button onclick={error.withoutVivify}>Play on without Vivify</button>{/if}</div></div>{:else if error?.kind === 'preview'}<div style={PREVIEW}><div>{error.text}</div>{'\n'}<button onclick={error.back}>Start page</button></div>{/if}
