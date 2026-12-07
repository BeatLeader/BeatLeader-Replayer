<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import type { Badge } from "./info-types.ts";

  interface Props {
    badge: Badge;
  }

  let { badge }: Props = $props();
</script>

<span
  class={badge.class ? `badge ${badge.class}` : "badge"}
  style:background={badge.background || undefined}
  title={badge.title}
>
  {#if badge.star}<Icon name="star" />{" "}{/if}{badge.text}
</span>
