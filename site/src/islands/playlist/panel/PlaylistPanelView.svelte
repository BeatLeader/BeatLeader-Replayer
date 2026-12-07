<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import { getAllContexts, mount, type Component } from "svelte";
  import { setIcons, type IconPaths } from "#lib/icons.ts";
  import { listenItems } from "./item-events.ts";
  import Items from "./Items.svelte";
  import Status from "./Status.svelte";
  import Visibility from "./Visibility.svelte";
  import VoteBox from "./VoteBox.svelte";
  import type { PlaylistPanel } from "./playlist-panel.svelte.ts";

  interface Props {
    panel: PlaylistPanel;
    icons: IconPaths;
  }

  let { panel, icons }: Props = $props();

  setIcons(() => icons);
  const context = getAllContexts();

  // The parts the server leaves empty are drawn in the browser only.
  function part(component: Component<{ panel: PlaylistPanel }>) {
    return (target: HTMLElement) => {
      mount(component, { target, props: { panel }, context });
    };
  }

  function items(list: HTMLElement) {
    mount(Items, { target: list, props: { panel }, context });
    return listenItems(panel, list);
  }

  function display(shown: boolean | undefined): string | undefined {
    return shown === undefined ? undefined : shown ? "" : "none";
  }

  function coverChosen(event: Event & { currentTarget: HTMLInputElement }) {
    const file = event.currentTarget.files?.[0];
    event.currentTarget.value = "";
    panel.editing.uploadCover(file);
  }

  function submitInfo(event: SubmitEvent) {
    event.preventDefault();
    panel.editing.submitInfo();
  }
</script>

<button
  id="playlistToggle"
  title={panel.collapsed ? "Show playlist" : "Hide playlist"}
  aria-expanded={panel.mounted ? !panel.collapsed : undefined}
  onclick={() => panel.toggleCollapsed()}
>
  <Icon name="chevron-right" />
</button>
<div id="playlistContent">
  <div id="playlistHeader">
    <label id="playlistCoverContainer">
      <img id="playlistCover" alt="" src={panel.header?.cover} /><span
        id="playlistCoverEdit"
        title="Change cover"
      >
        <Icon name="image" />
      </span><input
        id="playlistCoverInput"
        type="file"
        accept=".jpg,.jpeg,.png,.gif"
        disabled={!panel.header?.canEdit}
        onchange={coverChosen}
      />
    </label>
    <div id="playlistInfo">
      <a
        id="playlistTitle"
        target="_blank"
        rel="noopener"
        href={panel.header?.href ?? undefined}
        title={panel.header?.title}
      >
        {panel.header?.title ?? ""}
      </a>
      <a
        id="playlistOwner"
        target="_blank"
        rel="noopener"
        href={panel.header?.ownerHref ?? undefined}
        style:display={display(panel.header?.ownerShown)}
      >
        <img
          id="playlistOwnerAvatar"
          alt=""
          src={panel.header?.ownerAvatar ?? undefined}
          style:display={display(
            panel.header ? panel.header.ownerAvatar !== null : undefined,
          )}
        /><span id="playlistOwnerName">{panel.header?.ownerName ?? ""}</span>
      </a>
      <div id="playlistBadges">
        <button
          id="playlistVisibility"
          class={["playlistBadge", panel.header?.visibility.public && "public"]}
          disabled={!panel.header?.visibility.enabled}
          title={panel.header?.visibility.title}
          onclick={() => panel.editing.toggleVisibility()}
          {@attach part(Visibility)}
        ></button><span
          id="playlistRole"
          class="playlistBadge"
          style:display={display(panel.header?.editor)}
        >
          <Icon name="user-pen" /> You can edit
        </span>
      </div>
    </div>
    <div id="playlistHeaderButtons">
      <button
        id="playlistEditInfo"
        class="playlistIconButton"
        title="Edit title and description"
        onclick={() => panel.editing.editInfo()}
      >
        <Icon name="pen" />
      </button><button
        id="playlistCopy"
        class="playlistIconButton"
        title="Copy to your playlists"
        style:display={display(panel.header?.copy)}
        disabled={panel.editing.copying}
        onclick={() => panel.editing.copyPlaylist()}
      >
        <Icon name="copy" />
      </button>
    </div>
  </div>
  <p id="playlistDescription">{panel.header?.description ?? ""}</p>
  <form id="playlistInfoForm" onsubmit={submitInfo}>
    <input
      id="playlistTitleInput"
      class="playlistField"
      maxlength="200"
      placeholder="Title"
      required
      bind:this={panel.editing.titleInput}
    />
    <textarea
      id="playlistDescriptionInput"
      class="playlistField"
      maxlength="2000"
      rows="3"
      placeholder="Description"
      bind:this={panel.editing.descriptionInput}></textarea>
    <div class="playlistFormButtons">
      <button type="submit" class="playlistIconButton" title="Save">
        <Icon name="check" />
      </button><button
        type="button"
        id="playlistInfoCancel"
        class="playlistIconButton"
        title="Cancel"
        onclick={() => (panel.editing.editingInfo = false)}
      >
        <Icon name="xmark" />
      </button>
    </div>
  </form>
  <div id="playlistNav">
    <button
      id="playlistPrevious"
      class="playlistIconButton"
      title="Previous replay (Shift+P)"
      disabled={panel.nav.previous}
      onclick={() => panel.previous()}
    >
      <Icon name="backward-step" />
    </button>
    <span id="playlistPosition">{panel.nav.position}</span>
    <button
      id="playlistNext"
      class="playlistIconButton"
      title="Next replay (Shift+N)"
      disabled={panel.nav.next}
      onclick={() => panel.next()}
    >
      <Icon name="forward-step" />
    </button>
    <span id="playlistCountdown">
      <span id="playlistCountdownText">
        {panel.autoplayer.countdownText}
      </span><button
        id="playlistCountdownCancel"
        class="playlistIconButton"
        title="Cancel"
        onclick={() => panel.autoplayer.stopCountdown()}
      >
        <Icon name="xmark" />
      </button>
    </span>
    <label
      class="playlistToggleLabel"
      title="Play the next replay when one ends"
    >
      <span class="toggleButtonLabel">Autoplay</span><span class="switch">
        <input
          type="checkbox"
          id="playlistAutoplay"
          checked={panel.autoplay}
          oninput={(e) =>
            panel.setOption("playlistAutoplay", e.currentTarget.checked)}
        /><span class="slider"></span>
      </span>
    </label>
  </div>
  <div id="playlistMapOptions">
    <select
      id="playlistPick"
      class="settingSelect"
      title="Which score to watch on each map"
      value={panel.pick}
      onchange={(e) => panel.setOption("playlistPick", e.currentTarget.value)}
    >
      <option value="nomods">Top score without modifiers</option><option
        value="top"
      >
        Top score
      </option><option value="player">My score</option>
    </select>
    <select
      id="playlistDifficulties"
      class="settingSelect"
      title="Which difficulties of each map to watch: its hardest, the ones the playlist picked, or every one"
      value={panel.difficulties}
      onchange={(e) =>
        panel.setOption("playlistDifficulties", e.currentTarget.value)}
    >
      <option value="top">Top difficulty</option><option value="playlist">
        Playlist difficulties
      </option><option value="all">All difficulties</option>
    </select>
  </div>
  <div id="playlistVote" {@attach part(VoteBox)}></div>
  <p
    id="playlistStatus"
    class={panel.status.error ? "error" : undefined}
    {@attach part(Status)}
  ></p>
  <div id="playlistItems" bind:this={panel.itemsEl} {@attach items}></div>
</div>
