<script lang="ts">
  import type { HitScoreConfigs } from "../../app/hud/hit-score-configs.svelte.ts";

  interface Props {
    configs: HitScoreConfigs;
  }

  let { configs }: Props = $props();

  function act(run: () => void) {
    configs.say("");
    run();
  }
</script>

<!-- in the panel's #hsvMessage hint, which hides while this is empty -->
{#if configs.message.text}
  {@const message = configs.message}
  <span class={message.error ? "error" : undefined}>
    {message.text}
  </span>{#if message.action}
    {@const action = message.action}
    {" "}<button class="linkButton inlineLink" onclick={() => act(action.run)}>
      {action.label}
    </button>
  {/if}
{/if}
