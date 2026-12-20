<script lang="ts">
  import { onMount, untrack } from "svelte";
  import Icon from "./Icon.svelte";
  import type { NewMapRequest, VideoSongView } from "./new-map.ts";

  interface Props {
    idPrefix: string;
    videoId: (text: string) => string | null;
    video: (id: string) => VideoSongView;
    create: (request: NewMapRequest) => void;
    disabled?: boolean;
  }

  let {
    idPrefix,
    videoId,
    video: songOf,
    create,
    disabled = false,
  }: Props = $props();

  const CINEMA_KEY = "bsrEditor.newMapCinema";
  const ANALYZE_KEY = "bsrEditor.newMapAnalyze";
  const SONG_TYPES =
    "audio/*,.egg,.ogg,.opus,.mp3,.m4a,.aac,.wav,.flac,.webm,.weba";

  let link = $state("");
  let file = $state.raw<File | null>(null);
  let video = $state.raw<VideoSongView | null>(null);
  let taken: VideoSongView | null = null;
  let bpm = $state<number | null | undefined>(null);
  let cinema = $state(false);
  let analyze = $state(true);
  let pasted = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let fileInput: HTMLInputElement | undefined;

  const linkId = $derived(link.trim() ? videoId(link) : null);
  const song = $derived(video ?? file);

  function stored(key: string, fallback: boolean): boolean {
    try {
      const value = localStorage.getItem(key);
      return value === null ? fallback : value === "1";
    } catch {
      return fallback;
    }
  }

  function store(key: string, value: boolean) {
    try {
      localStorage.setItem(key, value ? "1" : "0");
    } catch {
      // this page only
    }
  }

  onMount(() => {
    cinema = stored(CINEMA_KEY, false);
    analyze = stored(ANALYZE_KEY, true);
  });

  function drop(current: VideoSongView | null) {
    if (current && current !== taken) current.cancel();
  }

  $effect(() => {
    const id = linkId;
    untrack(() => {
      const wait = pasted ? 0 : 500;
      pasted = false;
      clearTimeout(timer);
      if (video?.id === id) return;
      if (!id) {
        if (link.trim()) return;
        drop(video);
        video = null;
        return;
      }
      timer = setTimeout(() => {
        drop(video);
        file = null;
        video = songOf(id);
      }, wait);
    });
  });

  function picked(event: Event & { currentTarget: HTMLInputElement }) {
    const chosen = event.currentTarget.files?.[0] ?? null;
    event.currentTarget.value = "";
    if (!chosen) return;
    drop(video);
    video = null;
    link = "";
    file = chosen;
  }

  function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!song || disabled) return;
    if (video) taken = video;
    create({
      song,
      bpm: bpm != null && bpm > 0 ? bpm : null,
      cinema: !!video && cinema,
      analyze,
    });
  }

  const mb = (bytes: number) => (bytes / 1e6).toFixed(1);

  function videoState(v: VideoSongView): string {
    if (v.stage === "failed") return `The audio did not download: ${v.error}`;
    if (v.stage === "done") return `Audio ready (${mb(v.loaded)} MB)`;
    if (v.stage === "downloading")
      return v.total
        ? `Downloading the audio: ${mb(v.loaded)} of ${mb(v.total)} MB`
        : `Downloading the audio: ${mb(v.loaded)} MB`;
    return "Asking YouTube for the audio (8–15 s the first time)…";
  }
</script>

<form class="newMapForm" autocomplete="off" onsubmit={submit}>
  <div class="newMapRow">
    <input
      id={`${idPrefix}Link`}
      class="settingField newMapLink"
      type="text"
      inputmode="url"
      spellcheck="false"
      placeholder="YouTube or YouTube Music link"
      aria-label="The song: a YouTube or YouTube Music link"
      bind:value={link}
      onpaste={() => (pasted = true)}
    />
    <span class="newMapOr">or</span>
    <button
      type="button"
      class="settingButton"
      title="The song: any audio file this browser plays (Ogg Vorbis is kept as it is, the rest becomes Ogg Vorbis)"
      onclick={() => fileInput?.click()}
    >
      <Icon name="music" /> Song file…
    </button>
    <input
      id={`${idPrefix}File`}
      type="file"
      hidden
      accept={SONG_TYPES}
      bind:this={fileInput}
      onchange={picked}
    />
  </div>
  {#if link.trim() && !linkId}
    <p class="newMapNote error">Not a YouTube or YouTube Music link.</p>
  {/if}
  {#if video}
    <div class="newMapVideo">
      <img src={video.thumbnail} alt="" width="96" height="54" />
      <div class="newMapVideoText">
        <strong>{video.title ?? `YouTube video ${video.id}`}</strong>
        {#if video.channel}<span>{video.channel}</span>{/if}
        <span class={["newMapNote", video.stage === "failed" && "error"]}>
          {videoState(video)}
        </span>
      </div>
    </div>
  {:else if file}
    <p class="newMapNote">{file.name}</p>
  {/if}
  <div class="newMapRow">
    <label for={`${idPrefix}Bpm`}>BPM</label>
    <input
      id={`${idPrefix}Bpm`}
      class="settingField newMapBpm"
      type="number"
      min="10"
      max="1000"
      step="0.01"
      data-scrub-step="0.1"
      placeholder="detect"
      title="Empty: detected from the song"
      bind:value={bpm}
    />
  </div>
  {#if video}
    <label
      class="newMapSwitch"
      title="Writes cinema-video.json for the Cinema mod"
    >
      <span class="switch">
        <input
          id={`${idPrefix}Cinema`}
          type="checkbox"
          bind:checked={cinema}
          onchange={() => store(CINEMA_KEY, cinema)}
        /><span class="slider"></span>
      </span>
      Show the video on a Cinema screen
    </label>
  {/if}
  <label
    class="newMapSwitch"
    title="Drums, bass, vocals and the beats, to see which sound each note sits on. The models (about 200 MB) download once"
  >
    <span class="switch">
      <input
        id={`${idPrefix}Analyze`}
        type="checkbox"
        bind:checked={analyze}
        onchange={() => store(ANALYZE_KEY, analyze)}
      /><span class="slider"></span>
    </span>
    Analyze the song right away
  </label>
  <div class="newMapRow">
    <button
      type="submit"
      class="settingButton primary"
      disabled={disabled || !song || video?.stage === "failed"}
    >
      <Icon name="plus" /> Create map
    </button>
  </div>
</form>
