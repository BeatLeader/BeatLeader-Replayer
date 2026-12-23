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
  const user = $derived(ree.user as { name?: string; role?: string } | null | undefined);
  const supporter = $derived(!!user && hasProfileRole(user.role));
  const line = $derived(ree.profileLine(supporter));
  const absent = $derived(!profile || !!profile.none);
  const notice = $derived(ree.localNotice());
  const loginStatus = $derived.by(() => {
    if (!user) return "";
    const roles = String(user.role ?? "")
      .split(",")
      .map((r) => r.trim())
      .filter(Boolean);
    const roleText = roles.length ? roles.join(", ") : "none";
    return user.name
      ? `Logged in as ${user.name} (role: ${roleText}).`
      : `Logged in (role: ${roleText}).`;
  });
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
      Not logged in. Log in on
      <a
        class="inlineLink"
        href="https://beatleader.com/signin"
        target="_blank"
        rel="noopener noreferrer">beatleader.com</a
      >
      to keep your setup in your profile (Patreon Tipper or higher).
    </p>
    {@render message()}
  {:else}
    <p class="hint">{loginStatus}</p>
    <p class="hint">{line}</p>
    <div class="buttonRow">
      <button
        type="button"
        class="settingButton primary"
        disabled={!supporter || !!notice}
        title={!supporter
          ? "Requires a BeatLeader Patreon role (Tipper or higher)."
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
          ? "Requires a BeatLeader Patreon role (Tipper or higher)."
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
