<svelte:options runes={true} />

<script lang="ts">
  import type { CodecChoice } from "../../../app/render/codecs.ts";
  import {
    bitrateOf,
    codecOf,
    isFinished,
    savedFromHere,
    type RenderJob,
  } from "../../../app/render/jobs.ts";
  import {
    BITRATE_STEPS,
    CODEC_LABELS,
    FRAME_RATES,
    HEIGHTS,
    QUALITIES,
    QUALITY_LABELS,
    bitrateText,
    kbpsAt,
    positionOf,
    sizeText,
    type VideoCodec,
  } from "../../../app/render/spec.ts";
  import { usePanel } from "../context.ts";

  const EMPTY = "Add this replay to render it as a video file.";
  const REFRESH_MS = 500;

  const panel = usePanel();
  // src/app/render/queue.ts's, once the island is in
  const queue = $derived(panel.mounted ? (panel.views.render ?? null) : null);
  const view = $derived(queue?.view);
  const waiting = $derived(
    !!view && view.jobs.some((job) => job.status.kind === "waiting"),
  );
  const finished = $derived(!!view && view.jobs.some(isFinished));
  const codec = $derived(view ? codecOf(view) : "h264");
  const kbps = $derived(view ? bitrateOf(view) / 1000 : 0);
  const estimate = $derived(
    view && view.seconds !== null
      ? `About ${sizeText(kbps * 1000, view.seconds)} for this replay.`
      : `About ${sizeText(kbps * 1000, 60)} a minute.`,
  );

  // the open replay changes with no event of the panel's
  $effect(() => {
    const q = queue;
    if (!q || !panel.tabActive("rendering")) return;
    q.refresh();
    const timer = setInterval(() => q.refresh(), REFRESH_MS);
    return () => clearInterval(timer);
  });

  function codecLabel(choice: CodecChoice): string {
    const label = CODEC_LABELS[choice.codec];
    return choice.hardware ? label : `${label} (software)`;
  }

  function heightLabel(height: number): string {
    return height === 2160 ? "4K" : `${height}p`;
  }

  function minutesLeft(seconds: number): string {
    const minutes = Math.ceil(seconds / 60);
    return minutes <= 1 ? "under a minute left" : `${minutes} min left`;
  }

  function statusText(job: RenderJob): string {
    const status = job.status;
    switch (status.kind) {
      case "waiting":
        return "Waiting";
      case "loading":
        return "Loading the replay…";
      case "mixing":
        return "Mixing the sound…";
      case "rendering": {
        const percent =
          status.total > 0
            ? Math.min(100, Math.max(0, (status.done / status.total) * 100))
            : 0;
        let text = `Rendering ${percent.toFixed(0)}%`;
        if (status.speed > 0)
          text += ` · ${status.speed.toFixed(1)}× speed · ${minutesLeft(
            Math.max(0, status.total - status.done) / status.speed,
          )}`;
        return text;
      }
      case "done":
        return job.folder
          ? `Done · ${job.file} in ${job.folder}`
          : `Done · ${job.file}`;
      case "failed":
        return `Failed: ${status.error}`;
    }
  }

  function part(job: RenderJob): number {
    const status = job.status;
    return status.kind === "rendering" && status.total > 0
      ? Math.min(1, status.done / status.total)
      : 0;
  }
</script>

{#if queue && view}
  <h3>Queue</h3>
  {#if view.jobs.length === 0}
    <p class="hint renderHint">{EMPTY}</p>
  {/if}
  {#each view.jobs as job (job.id)}
    {@const stored = savedFromHere(job)}
    <div class="renderJob" data-job={job.id}>
      <div class="renderJobText">
        <span class="renderJobTitle" title={job.title}>{job.title}</span>
        <span
          class={["renderJobStatus", job.status.kind === "failed" && "error"]}
          title={job.status.kind === "failed" ? job.status.error : undefined}
        >
          {statusText(job)}
        </span>
        {#if job.status.kind === "rendering"}
          <span class="renderJobBar">
            <span style:width={`${part(job) * 100}%`}></span>
          </span>
        {/if}
      </div>
      {#if stored}
        <button
          type="button"
          class="settingButton"
          title="Download the video"
          onclick={() => queue.save(job.id)}
        >
          Save
        </button>
      {:else if job.status.kind === "failed"}
        <button
          type="button"
          class="settingButton"
          onclick={() => queue.retry(job.id)}
        >
          Retry
        </button>
      {/if}
      <button
        type="button"
        class="settingButton"
        title={stored ? "Delete the video from this site's storage" : undefined}
        onclick={() => queue.remove(job.id)}
      >
        {stored ? "Delete" : "Remove"}
      </button>
    </div>
  {/each}
  {#if !view.canAdd}
    <p class="hint">Open a replay to add it here.</p>
  {/if}
  {#if view.canAdd || view.running || waiting || finished}
    <div class="buttonRow">
      {#if view.canAdd}
        <button
          type="button"
          class="settingButton primary"
          onclick={() => queue.add()}
        >
          Add this replay
        </button>
      {/if}
      {#if view.running}
        <button
          type="button"
          class="settingButton"
          onclick={() => queue.pause()}
        >
          Pause
        </button>
      {:else if waiting}
        <button
          type="button"
          class="settingButton"
          onclick={() => queue.start()}
        >
          Start
        </button>
      {/if}
      {#if finished}
        <button
          type="button"
          class="settingButton"
          onclick={() => queue.clearFinished()}
        >
          Clear finished
        </button>
      {/if}
    </div>
  {/if}

  <h3>Video</h3>
  <div class="row">
    <span class="rowLabel">Resolution</span>
    <span class="segmented renderChoice" role="group" aria-label="Resolution">
      {#each HEIGHTS as height (height)}
        <button
          type="button"
          class={[view.height === height && "active"]}
          onclick={() => queue.setHeight(height)}
        >
          {heightLabel(height)}
        </button>
      {/each}
    </span>
  </div>
  <div class="row">
    <span class="rowLabel">Frame rate</span>
    <span class="segmented renderChoice" role="group" aria-label="Frame rate">
      {#each FRAME_RATES as fps (fps)}
        <button
          type="button"
          class={[view.fps === fps && "active"]}
          onclick={() => queue.setFps(fps)}
        >
          {fps} fps
        </button>
      {/each}
    </span>
  </div>
  {#if view.codecs && view.codecs.length > 1}
    <div class="row">
      <span class="rowLabel">Codec</span>
      <select
        class="settingSelect"
        aria-label="Codec"
        onchange={(event) =>
          queue.setCodec(event.currentTarget.value as VideoCodec)}
      >
        {#each view.codecs as choice (choice.codec)}
          <option value={choice.codec} selected={choice.codec === codec}>
            {codecLabel(choice)}
          </option>
        {/each}
      </select>
    </div>
  {/if}
  <div class="row">
    <span class="rowLabel">Quality</span>
    <span class="segmented renderChoice" role="group" aria-label="Quality">
      {#each QUALITIES as quality (quality)}
        <button
          type="button"
          class={[view.quality === quality && "active"]}
          onclick={() => queue.setQuality(quality)}
        >
          {QUALITY_LABELS[quality]}
        </button>
      {/each}
    </span>
  </div>
  <div class="row range">
    <span class="rowLabel">Bitrate</span>
    <input
      class="settingRange"
      type="range"
      aria-label="Bitrate"
      min="0"
      max={BITRATE_STEPS}
      step="1"
      value={positionOf(kbps)}
      oninput={(event) =>
        queue.setBitrate(kbpsAt(event.currentTarget.valueAsNumber))}
    />
    <output class="rowValue">{bitrateText(kbps)}</output>
  </div>
  <p class="hint renderHint">{estimate}</p>
  <p class="hint">For videos added from now on.</p>

  <h3>Folder</h3>
  <p class="hint renderHint">
    {#if view.folder}
      Videos go to the folder {view.folder}.
    {:else}
      Videos stay in this site's storage until you save them.
    {/if}
  </p>
  {#if view.canPickFolder}
    <div class="buttonRow">
      <button
        type="button"
        class="settingButton"
        onclick={() => queue.pickFolder()}
      >
        Choose folder
      </button>
      {#if view.folder}
        <button
          type="button"
          class="settingButton"
          onclick={() => queue.forgetFolder()}
        >
          Use site storage
        </button>
      {/if}
    </div>
  {/if}
  <p class="hint">
    Each video uses your settings as they were on render start.
  </p>
{/if}
