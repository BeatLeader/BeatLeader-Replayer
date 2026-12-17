<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import { setIcons, type IconPaths } from "#lib/icons.ts";
  import {
    CLIP_FILES,
    CLIP_FORMATS,
    CLIP_RATES,
    CLIP_SIZES,
    type ClipRect,
  } from "../../app/render/spec.ts";
  import { FULL_VIEW, type ClipTool } from "./clip.svelte.ts";
  import { bytes, clamp, clock, percent } from "./format.ts";

  interface Props {
    clip: ClipTool;
    icons: IconPaths;
  }

  let { clip, icons }: Props = $props();

  setIcons(() => icons);

  type Grab =
    "draw" | "move" | "n" | "s" | "e" | "w" | "ne" | "nw" | "se" | "sw";
  const HANDLES: Grab[] = ["n", "s", "e", "w", "ne", "nw", "se", "sw"];

  let layer = $state<HTMLElement>();
  let drag: {
    grab: Grab;
    id: number;
    x: number;
    y: number;
    rect: ClipRect;
  } | null = null;

  const rect = $derived(clip.rect);
  const status = $derived(clip.status);
  const full = $derived(
    rect.x0 === 0 && rect.y0 === 0 && rect.x1 === 1 && rect.y1 === 1,
  );

  // a drag the tool closed on gets no pointerup
  $effect(() => {
    if (!clip.open) drag = null;
  });

  function point(event: PointerEvent): [number, number] {
    const box = layer!.getBoundingClientRect();
    return [
      clamp((event.clientX - box.left) / box.width),
      clamp((event.clientY - box.top) / box.height),
    ];
  }

  // the whole view's rectangle is drawn anew from inside too
  function down(event: PointerEvent, grab: Grab) {
    if (event.button > 0 || clip.busy || status.kind === "done") return;
    if (grab === "move" && full) grab = "draw";
    event.stopPropagation();
    event.preventDefault();
    const [x, y] = point(event);
    layer!.setPointerCapture(event.pointerId);
    drag = { grab, id: event.pointerId, x, y, rect: { ...rect } };
    if (grab === "draw") clip.setRect({ x0: x, y0: y, x1: x, y1: y });
  }

  function move(event: PointerEvent) {
    if (!drag || event.pointerId !== drag.id) return;
    const [x, y] = point(event);
    const { grab, rect: from } = drag;
    const [dx, dy] = [x - drag.x, y - drag.y];
    if (grab === "draw") {
      clip.setRect({ x0: drag.x, y0: drag.y, x1: x, y1: y });
    } else if (grab === "move") {
      const [w, h] = [from.x1 - from.x0, from.y1 - from.y0];
      const x0 = clamp(from.x0 + dx, 0, 1 - w);
      const y0 = clamp(from.y0 + dy, 0, 1 - h);
      clip.setRect({ x0, y0, x1: x0 + w, y1: y0 + h });
    } else {
      clip.setRect({
        x0: grab.includes("w") ? from.x0 + dx : from.x0,
        x1: grab.includes("e") ? from.x1 + dx : from.x1,
        y0: grab.includes("n") ? from.y0 + dy : from.y0,
        y1: grab.includes("s") ? from.y1 + dy : from.y1,
      });
    }
  }

  function up(event: PointerEvent) {
    if (!drag || event.pointerId !== drag.id) return;
    drag = null;
  }

  function key(event: KeyboardEvent) {
    if (!clip.open || event.key !== "Escape") return;
    if (clip.busy) clip.cancel();
    else clip.close();
  }
</script>

<svelte:window onkeydown={key} />
{#if clip.open}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class={["clipLayer", status.kind !== "idle" && "settled"]}
    bind:this={layer}
    onpointerdown={(event) => down(event, "draw")}
    onpointermove={move}
    onpointerup={up}
    onpointercancel={up}
  >
    <div
      class="clipRect"
      style:left={percent(rect.x0)}
      style:top={percent(rect.y0)}
      style:width={percent(rect.x1 - rect.x0)}
      style:height={percent(rect.y1 - rect.y0)}
      onpointerdown={(event) => down(event, "move")}
    >
      {#each HANDLES as grab (grab)}
        <span
          class="clipHandle {grab}"
          onpointerdown={(event) => down(event, grab)}
        ></span>
      {/each}
      <span class="clipDims">{clip.output[0]}×{clip.output[1]}</span>
    </div>
  </div>
  <div class="clipBar" role="dialog" aria-label="Clip">
    {#if status.kind === "done"}
      <img class="clipPreview" src={status.url} alt="The clip" />
      <div class="clipRow">
        <span class="clipInfo">
          {bytes(status.file.size)} · {status.width}×{status.height}
        </span>
        <span class="clipActions">
          <button
            type="button"
            class="settingButton primary"
            onclick={() => clip.save()}
          >
            <Icon name="file-export" />Save {CLIP_FILES[status.format].label}
          </button>
          {#if clip.canShare()}<button
              type="button"
              class="settingButton"
              onclick={() => clip.share()}
            >
              Share
            </button>{/if}
          <button
            type="button"
            class="settingButton"
            onclick={() => clip.again()}
          >
            Change
          </button>
          <button
            type="button"
            class="iconButton"
            title="Close (Esc)"
            onclick={() => clip.close()}
          >
            <Icon name="xmark" />
          </button>
        </span>
      </div>
    {:else if status.kind === "rendering"}
      <div class="clipRow">
        <span class="clipInfo">
          Making the {CLIP_FILES[clip.format].label}… {Math.floor(
            (status.done / status.total) * 100,
          )}%
        </span>
        <button
          type="button"
          class="settingButton"
          onclick={() => clip.cancel()}
        >
          Cancel
        </button>
      </div>
      <span class="clipProgress">
        <span style:width={percent(status.done / status.total)}></span>
      </span>
    {:else}
      <div class="clipRow">
        <span class="clipTitle"><Icon name="scissors" />Clip</span>
        <span class="clipInfo">
          {clock(clip.from)} – {clock(clip.until)} · {(
            clip.until - clip.from
          ).toFixed(1)} s
        </span>
        <button
          type="button"
          class="iconButton"
          title="Close (Esc)"
          onclick={() => clip.close()}
        >
          <Icon name="xmark" />
        </button>
      </div>
      <div class="clipRow">
        <span class="segmented renderChoice" role="group" aria-label="Size">
          {#each CLIP_SIZES as size (size)}<button
              type="button"
              class={[clip.size === size && "active"]}
              title="{size} pixels on the longer side"
              onclick={() => clip.setSize(size)}
            >
              {size} px
            </button>{/each}
        </span>
        <span
          class="segmented renderChoice"
          role="group"
          aria-label="Frame rate"
        >
          {#each CLIP_RATES as fps (fps)}<button
              type="button"
              class={[clip.fps === fps && "active"]}
              onclick={() => clip.setFps(fps)}
            >
              {fps} fps
            </button>{/each}
        </span>
      </div>
      <div class="clipRow">
        <span class="segmented renderChoice" role="group" aria-label="Format">
          {#each CLIP_FORMATS as format (format)}<button
              type="button"
              class={[clip.format === format && "active"]}
              onclick={() => clip.setFormat(format)}
            >
              {CLIP_FILES[format].label}
            </button>{/each}
        </span>
        <button
          type="button"
          class="settingButton"
          disabled={full}
          onclick={() => clip.setRect(FULL_VIEW)}
        >
          Whole view
        </button>
        <button
          type="button"
          class="settingButton primary"
          onclick={() => clip.make()}
        >
          Make {CLIP_FILES[clip.format].label}
        </button>
      </div>
      {#if status.kind === "failed"}<p class="clipError">{status.error}</p>{/if}
      <p class="clipHint">
        Drag on the view to frame it, and the handles on the timeline to set its
        start and end.
      </p>
    {/if}
  </div>
{/if}
