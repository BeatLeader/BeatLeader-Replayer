<script lang="ts">
  import type { ChatPanel } from "./chat-panel.svelte.ts";

  interface Props {
    panel: ChatPanel;
  }

  // The bar's chat button with the unread count.
  let { panel }: Props = $props();
</script>

<button
  type="button"
  class={["barButton", "lcButton", !panel.hidden && "active"]}
  title="Chat (C)"
  onclick={() => panel.setHidden(!panel.hidden)}
>
  <span aria-hidden="true">💬</span><span
    class="lcBadge"
    hidden={panel.badge === null}
  >
    {panel.badge ?? ""}
  </span>
</button>
