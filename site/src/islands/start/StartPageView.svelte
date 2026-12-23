<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import { setIcons, type IconPaths } from "#lib/icons.ts";
  import NewMapForm from "#lib/NewMapForm.svelte";
  import MapCard from "./MapCard.svelte";
  import MapsFolderView from "#lib/MapsFolderView.svelte";
  import ScoreCard from "./ScoreCard.svelte";
  import { TABS, type StartPage, type Tab } from "./start-page.svelte.ts";

  interface Props {
    page: StartPage;
    icons: IconPaths;
  }

  let { page, icons }: Props = $props();

  setIcons(() => icons);

  const PLACEHOLDERS: Record<Tab, string> = {
    replays: "Score id or link",
    maps: "bsr code, map page or zip link",
    editor: "bsr code, map page or zip link to edit",
  };
  const LABELS: Record<Tab, string> = {
    replays: "A replay: score id or link",
    maps: "A map: bsr code, map page or zip link",
    editor: "A map to edit: bsr code, map page or zip link",
  };
  const ACCEPT: Record<Tab, string> = {
    replays: ".bsor,.bsortemp,.tarf,.zip,.bplist,.bsorlist",
    maps: ".zip",
    editor: ".zip",
  };

  const tabButtons: Partial<Record<Tab, HTMLButtonElement>> = {};
  let fileInput: HTMLInputElement | undefined;
  let folderInput: HTMLInputElement | undefined;
  const editing = $derived(page.mounted && page.tab === "editor");

  const listTitle = $derived.by(() => {
    if (!page.mounted) return "";
    if (page.tab === "replays") return "Most viewed replays · past 2 weeks";
    return page.local ? "My maps" : "Trending maps · past week";
  });

  function tabIndex(tab: Tab): number | undefined {
    if (!page.mounted) return undefined;
    return page.tab === tab ? 0 : -1;
  }

  // ← / → move between the tabs
  function tabKey(event: KeyboardEvent) {
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    event.preventDefault();
    const step = event.key === "ArrowRight" ? 1 : TABS.length - 1;
    page.setTab(TABS[(TABS.indexOf(page.tab) + step) % TABS.length], true);
    tabButtons[page.tab]?.focus();
  }

  function submit(event: SubmitEvent) {
    event.preventDefault();
    page.submit();
  }

  function filesChosen(event: Event & { currentTarget: HTMLInputElement }) {
    const files = [...(event.currentTarget.files ?? [])];
    event.currentTarget.value = "";
    page.openFiles(files);
  }
</script>

<div class="startBg" aria-hidden="true">
  <img
    id="startBgImage"
    alt=""
    src={page.background.src}
    data-env={page.background.env}
    class={{ shown: page.background.shown }}
  />
</div>
<main class="startCard" aria-labelledby="startTitle">
  <div class="startHead">
    <h1 id="startTitle">
      <img
        class="startIcon"
        src="assets/img/replayer-icon.svg"
        alt=""
        width="36"
        height="36"
      />BeatLeader Replayer
    </h1>
    <div class="segmented startTabs" role="tablist" aria-label="Open">
      <button
        type="button"
        role="tab"
        id="startTabReplays"
        aria-selected={page.tab === "replays"}
        tabindex={tabIndex("replays")}
        bind:this={tabButtons.replays}
        onclick={() => page.setTab("replays", true)}
        onkeydown={tabKey}
      >
        Replays
      </button>
      <button
        type="button"
        role="tab"
        id="startTabMaps"
        aria-selected={page.tab === "maps"}
        tabindex={tabIndex("maps")}
        bind:this={tabButtons.maps}
        onclick={() => page.setTab("maps", true)}
        onkeydown={tabKey}
      >
        Maps
      </button>
      <button
        type="button"
        role="tab"
        id="startTabEditor"
        aria-selected={page.tab === "editor"}
        tabindex={tabIndex("editor")}
        bind:this={tabButtons.editor}
        onclick={() => page.setTab("editor", true)}
        onkeydown={tabKey}
      >
        Editor <span class="betaTag">BETA</span>
      </button>
    </div>
  </div>
  <form id="startForm" class="startForm" autocomplete="off" onsubmit={submit}>
    <input
      id="startInput"
      type="text"
      inputmode="url"
      spellcheck="false"
      enterkeyhint="go"
      placeholder={PLACEHOLDERS[page.tab]}
      aria-label={page.mounted ? LABELS[page.tab] : undefined}
      aria-describedby="startHint"
      bind:value={page.query}
      bind:this={page.input}
      oninput={() => (page.errorShown = false)}
      onpaste={() => setTimeout(() => page.openPasted(), 0)}
    />
    <button type="submit" class="startOpen">Open</button>
    <button
      type="button"
      id="startFile"
      class="startIconButton"
      title={editing
        ? "Edit a map zip from this computer"
        : "Open a file (.bsor, a map .zip, .bplist, .bsorlist)"}
      aria-label={editing ? "Edit a map zip" : "Open a file"}
      onclick={() => fileInput?.click()}
    >
      <Icon name="folder-open" />
    </button>
    <input
      id="startFileInput"
      type="file"
      multiple
      hidden
      accept={page.mounted ? ACCEPT[page.tab] : undefined}
      bind:this={fileInput}
      onchange={filesChosen}
    />
  </form>
  <p
    id="startHint"
    class={["startHint", page.hint.error && "error"]}
    aria-live="polite"
  >
    {page.hint.text}
  </p>
  <section
    id="startEdit"
    class="startEdit"
    aria-labelledby="startEditTitle"
    hidden={!editing}
  >
    <h2 id="startEditTitle">New map</h2>
    <NewMapForm
      idPrefix="startNew"
      videoId={page.videoId}
      video={page.videoSong}
      create={(request) => page.newMap(request)}
    />
    <h2>From this computer</h2>
    <div class="startNewMap">
      <button
        type="button"
        class="settingButton"
        title="A map zip"
        onclick={() => fileInput?.click()}
      >
        <Icon name="file-import" /> Map zip…
      </button>
      <button
        type="button"
        class="settingButton"
        title="A map folder: Info.dat, the difficulty files and the song"
        onclick={() => folderInput?.click()}
      >
        <Icon name="folder-open" /> Map folder…
      </button>
      <input
        type="file"
        hidden
        webkitdirectory
        multiple
        bind:this={folderInput}
        onchange={filesChosen}
      />
    </div>
    <div class="startEditMaps" hidden={page.mounted && !page.hasMapsFolder}>
      <h2>My maps</h2>
      <MapsFolderView folder={page.mapsFolder} edit />
    </div>
  </section>
  <section class="startList" aria-labelledby="startListTitle" hidden={editing}>
    <div class="startListHead">
      <h2 id="startListTitle">{listTitle}</h2>
      <div
        class="segmented startSource"
        role="group"
        aria-label="Which maps"
        hidden={page.mounted && (page.tab !== "maps" || !page.hasMapsFolder)}
      >
        <button
          type="button"
          data-source="trending"
          aria-pressed={page.source === "trending"}
          onclick={() => page.setSource("trending", true)}
        >
          Trending
        </button>
        <button
          type="button"
          data-source="local"
          aria-pressed={page.source === "local"}
          onclick={() => page.setSource("local", true)}
        >
          My maps
        </button>
      </div>
      <button
        type="button"
        id="startRandom"
        class="startRandom"
        title="A random BeatLeader replay"
        hidden={page.local}
        onclick={() => page.random()}
      >
        <Icon name="circle-play" /> Random replay
      </button>
    </div>
    <div id="startLocal" class="startLocal" hidden={!page.local}>
      <MapsFolderView folder={page.mapsFolder} />
    </div>
    <div
      id="startItems"
      class="startItems"
      role="list"
      hidden={page.local}
      aria-busy={page.shown ? page.shown.state === "loading" : undefined}
    >
      {#if page.shown?.state === "loading"}
        <p class="startEmpty">Loading…</p>
      {:else if page.shown?.state === "failed"}
        <p class="startEmpty">The list did not load.</p>
      {:else if page.shown?.state === "empty"}
        <p class="startEmpty">Nothing here right now.</p>
      {:else if page.shown?.state === "replays"}
        {#each page.shown.scores as score (score)}
          <ScoreCard
            {score}
            difficultyName={page.difficultyName}
            compact={page.compact}
            accuracy={page.accuracy}
            onclick={(event) => page.openScore(event, score)}
          />
        {/each}
      {:else if page.shown?.state === "maps"}
        {#each page.shown.maps as map (map)}
          <MapCard
            {map}
            compact={page.compact}
            difficulties={page.difficulties}
            onclick={(event) => page.openMap(event, map)}
          />
        {/each}
      {/if}
    </div>
  </section>
</main>
