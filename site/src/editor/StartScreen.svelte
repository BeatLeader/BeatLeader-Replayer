<script lang="ts">
  import { onMount } from "svelte";
  import Icon from "#lib/Icon.svelte";
  import MapsFolderView from "#lib/MapsFolderView.svelte";
  import NewMapForm from "#lib/NewMapForm.svelte";
  import { readPickedFiles } from "#lib/read-files.ts";
  import { VideoSong } from "./song/video.svelte.ts";
  import type { EditorState } from "./state/state.svelte.ts";

  let { state: s }: { state: EditorState } = $props();
  let text = $state("");

  onMount(() => void s.maps?.show());

  function progress(c: NonNullable<EditorState["creating"]>): string {
    const v = c.video;
    if (v?.stage === "waiting")
      return "Asking YouTube for the audio (8–15 s the first time)…";
    const done = v ? (v.total ? v.loaded / v.total : null) : c.done;
    return `${c.stage}…${done === null ? "" : ` ${Math.round(done * 100)}%`}`;
  }

  async function files(list: FileList | null) {
    if (!list || !list.length) return;
    await s.open(await readPickedFiles(list));
  }

  function submit(e: SubmitEvent) {
    e.preventDefault();
    if (text.trim()) s.openText(text);
  }
</script>

<div class="start">
  <div class="start-card">
    <h2>Open a map</h2>
    <section>
      <form class="ed-row" autocomplete="off" onsubmit={submit}>
        <input
          id="bs-key"
          class="settingField"
          type="text"
          spellcheck="false"
          placeholder="bsr code, map page, map hash or zip link"
          aria-label="A map: bsr code, map page, map hash or zip link"
          title="A bsr code (3f2a1), a BeatSaver or BeatLeader map page, a map preview link, a map hash or a zip link"
          bind:value={text}
        />
        <button
          type="submit"
          class="settingButton primary"
          disabled={s.busy || !text.trim()}
        >
          Open
        </button>
      </form>
      <div class="ed-row">
        <label class="settingButton" title="A map zip from this computer">
          <Icon name="file-import" /> Map zip…
          <input
            id="zip"
            type="file"
            accept=".zip"
            onchange={(e) => files((e.target as HTMLInputElement).files)}
          />
        </label>
        <label
          class="settingButton"
          title="A map folder: Info.dat, the difficulty files and the song (.ogg / .egg)"
        >
          <Icon name="folder-open" /> Map folder…
          <input
            id="folder"
            type="file"
            webkitdirectory
            multiple
            onchange={(e) => files((e.target as HTMLInputElement).files)}
          />
        </label>
      </div>
    </section>
    {#if s.maps}
      <h2>My maps</h2>
      <section class="my-maps">
        <MapsFolderView folder={s.maps} edit />
      </section>
    {/if}
    <h2>New map</h2>
    <section>
      <NewMapForm
        idPrefix="edNew"
        videoId={s.videoId}
        video={(id) => new VideoSong(id)}
        create={(request) => s.newMap(request)}
        disabled={s.busy}
      />
      {#if s.creating}
        <p class="ed-hint">{progress(s.creating)}</p>
      {/if}
    </section>
  </div>
</div>
