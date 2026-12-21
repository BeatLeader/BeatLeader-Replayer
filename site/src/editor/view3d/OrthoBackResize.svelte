<script lang="ts">
  import type { View3D } from "./view3d.svelte.ts";

  let { v }: { v: View3D } = $props();

  const ASPECT = 1.333;
  const REACH = 44;
  let frame: HTMLDivElement;
  let near = $state(false);
  let resizing = $state(false);

  $effect(() => {
    const host = frame.parentElement!;
    const onMove = (e: PointerEvent) => {
      const r = host.getBoundingClientRect();
      const w = r.width * v.orthoBackScale;
      near =
        e.clientX >= r.right - w - REACH &&
        e.clientY >= r.bottom - w / ASPECT - REACH;
    };
    const onLeave = () => (near = false);
    host.addEventListener("pointermove", onMove);
    host.addEventListener("pointerleave", onLeave);
    return () => {
      host.removeEventListener("pointermove", onMove);
      host.removeEventListener("pointerleave", onLeave);
    };
  });

  function startResize(e: PointerEvent) {
    e.preventDefault();
    e.stopPropagation();
    const r = frame.parentElement!.getBoundingClientRect();
    resizing = true;
    const onMove = (ev: PointerEvent) => {
      const w = Math.max(
        r.right - ev.clientX,
        (r.bottom - ev.clientY) * ASPECT,
      );
      v.setOrthoBackScale(w / Math.max(1, r.width));
    };
    const onUp = () => {
      resizing = false;
      removeEventListener("pointermove", onMove);
      removeEventListener("pointerup", onUp);
    };
    addEventListener("pointermove", onMove);
    addEventListener("pointerup", onUp);
  }
</script>

<div
  bind:this={frame}
  class="ortho-resize-frame"
  class:visible={near || resizing}
  style:width={`${v.orthoBackScale * 100}%`}
>
  <div
    class="ortho-resize-handle"
    role="slider"
    tabindex="-1"
    aria-label="Resize orthographic view"
    aria-valuenow={Math.round(v.orthoBackScale * 100)}
    title="Drag to resize orthographic view"
    onpointerdown={startResize}
  ></div>
</div>
