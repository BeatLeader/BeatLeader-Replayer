<script lang="ts">
  import { getIcons } from "./icons.ts";

  interface Props {
    name: string;
    class?: string;
  }

  // `class`: classes beside .icon
  let { name, class: extra }: Props = $props();

  const icons = getIcons();
</script>

<svg
  class={extra ? `icon ${extra}` : "icon"}
  viewBox="0 0 24 24"
  aria-hidden="true"
>
  {@html icons()[name]}
</svg>
