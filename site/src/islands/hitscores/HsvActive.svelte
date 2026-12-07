<script lang="ts">
  import type { HitScoreConfigs } from "../../app/hud/hit-score-configs.svelte.ts";

  interface Props {
    configs: HitScoreConfigs;
  }

  let { configs }: Props = $props();
</script>

<!-- in the panel's #hsvActive hint -->
{configs.active}
