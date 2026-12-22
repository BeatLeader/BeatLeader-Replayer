<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import { hasProfileRole } from "../../app/settings/colors.ts";
  import type { ReeSabers } from "../../app/reesabers/reesabers.svelte.ts";

  interface Props {
    ree: ReeSabers;
  }

  // The setup in the BeatLeader profile: saved, loaded, removed (supporters' setups show on their replays).
  let { ree }: Props = $props();

  const profile = $derived(ree.profile);
  const user = $derived(ree.user);
  const supporter = $derived(!!user && hasProfileRole(user.role));
  const line = $derived(ree.profileLine(supporter));
  const absent = $derived(!profile || !!profile.none);
  const notice = $derived(ree.localNotice());
</script>

{#snippet message()}
  <p class={["hint", ree.message.error && "error"]} role="status">
    {ree.message.text}
  </p>
{/snippet}

<div class="rsProfile">
  <div class="rsSubhead">BeatLeader profile</div>
  {#if user === undefined}
    <p class="hint">Checking your login...</p>
    {@render message()}
  {:else if !user}
    <p class="hint">
      Log in on BeatLeader to keep your setup in your profile. Supporters' saved
      setups show on their replays.
    </p>
    {@render message()}
  {:else}
    <p class="hint">{line}</p>
    <div class="buttonRow">
      <button
        type="button"
        class="settingButton primary"
        disabled={!supporter || !!notice}
        title={!supporter
          ? "For supporters."
          : (notice ?? "Save your setup to your BeatLeader profile.")}
        onclick={() => ree.saveProfile()}
      >
        <Icon name="file-export" />Save to my profile
      </button>
      <button
        type="button"
        class="settingButton"
        disabled={absent || !supporter}
        title={!supporter
          ? "For supporters."
          : "Replace your setup here with your profile's."}
        onclick={() => profile && profile.setup && ree.keep(profile.setup)}
      >
        <Icon name="file-import" />Load from my profile
      </button>
      <button
        type="button"
        class="settingButton"
        disabled={absent}
        title="Remove the setup from your profile."
        onclick={() => ree.removeProfile()}
      >
        <Icon name="trash-can" />Remove
      </button>
    </div>
    {@render message()}
  {/if}
</div>
