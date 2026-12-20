<script lang="ts">
  import { onMount, untrack } from "svelte";
  import ICON_PATHS from "../../../shared/icons.json" with { type: "json" };
  import { controlOwnsKey } from "#lib/controls.ts";
  import { setIcons } from "#lib/icons.ts";
  import type { EditorState } from "./state/state.svelte.ts";
  import type { Tool } from "./state/model.ts";
  import TopBar from "./TopBar.svelte";
  import StartScreen from "./StartScreen.svelte";
  import Transport from "./Transport.svelte";
  import Timeline from "./timeline/Timeline.svelte";
  import {
    insertKeys,
    removeKeysAt,
    selectionToKeys,
  } from "./lights/key-edits.ts";
  import { pickedGroup } from "./lights/groups.ts";
  import { seekKey } from "./lights/track-read.ts";
  import NotesPanel from "./panels/NotesPanel.svelte";
  import LightsPanel from "./lights/LightsPanel.svelte";
  import TimingPanel from "./panels/TimingPanel.svelte";
  import InfoPanel from "./panels/InfoPanel.svelte";
  import Edit3D from "./view3d/Edit3D.svelte";
  import EnvPanel from "./view3d/EnvPanel.svelte";
  import { sharedPanes } from "./panes.svelte.ts";

  let { state: s }: { state: EditorState } = $props();
  const panes = sharedPanes();
  let view: HTMLDivElement;
  setIcons(() => ICON_PATHS);

  $effect(() => {
    s.preview.marks(s.selectionMarks());
  });

  $effect(() => {
    void s.selection;
    untrack(() => selectionToKeys(s));
  });

  let resizing: { side: boolean; at: number; from: number } | null = null;
  function resizeDown(e: PointerEvent, side: boolean) {
    if (e.button !== 0) return;
    resizing = {
      side,
      at: side ? e.clientX : e.clientY,
      from: side ? panes.sideWidth : panes.timelineHeight,
    };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }
  function resizeMove(e: PointerEvent) {
    if (!resizing) return;
    if (resizing.side)
      panes.sideWidth = resizing.from + resizing.at - e.clientX;
    else panes.timelineHeight = resizing.from + resizing.at - e.clientY;
  }
  function resizeUp() {
    if (!resizing) return;
    if (resizing.side) panes.saveSide();
    else panes.saveTimeline();
    resizing = null;
  }

  const TOOL_KEYS: Record<string, Tool> = {
    "0": "select",
    "1": "red",
    "2": "blue",
    "3": "bomb",
    "4": "wall",
    "5": "delete",
    "6": "arc",
    "7": "chain",
  };
  const DIRECTION_KEYS: Record<string, number> = {
    w: 0,
    s: 1,
    a: 2,
    d: 3,
    q: 4,
    e: 5,
    z: 6,
    c: 7,
    x: 8,
  };
  const CARDINAL_KEYS = new Set(["w", "a", "s", "d"]);
  const SPACE_HOLD_MS = 250;
  const CHORD_RELEASE_MS = 90;
  const heldDirs = new Set<string>();
  let chordReleaseTimer: ReturnType<typeof setTimeout> | null = null;
  let spaceHold: { returnTime: number; downAt: number } | null = null;

  function clearChordRelease() {
    if (chordReleaseTimer !== null) {
      clearTimeout(chordReleaseTimer);
      chordReleaseTimer = null;
    }
  }

  function directionForHeld(key?: string): number {
    if (heldDirs.has("w") && heldDirs.has("a")) return 4;
    if (heldDirs.has("w") && heldDirs.has("d")) return 5;
    if (heldDirs.has("s") && heldDirs.has("a")) return 6;
    if (heldDirs.has("s") && heldDirs.has("d")) return 7;
    if (key && key in DIRECTION_KEYS) return DIRECTION_KEYS[key];
    for (const k of heldDirs) {
      if (k in DIRECTION_KEYS) return DIRECTION_KEYS[k];
    }
    return s.direction;
  }

  function releaseSpace(forceReturn = false) {
    if (!spaceHold) return;
    const { returnTime, downAt } = spaceHold;
    spaceHold = null;
    if (forceReturn || performance.now() - downAt >= SPACE_HOLD_MS) {
      s.preview.pause();
      s.seek(returnTime);
    }
  }

  // controlOwnsKey passes Ctrl keys on: text fields keep them for their own undo, copy and paste
  const TEXT_FIELD =
    "textarea, input:not([type=checkbox], [type=radio], [type=range], [type=color], [type=file], [type=submit])";

  function onKey(e: KeyboardEvent) {
    // not e.cancelBubble: edit mode stops every key on <html>
    if (controlOwnsKey(e)) return;
    const target = e.target as HTMLElement | null;
    if (
      target?.nodeType === 1 &&
      (target.isContentEditable || target.matches(TEXT_FIELD)) &&
      e.key !== "Escape"
    )
      return;
    if (!s.editor) return;
    const ctrl = e.ctrlKey || e.metaKey;
    const key = e.key.toLowerCase();
    const step = 1 / s.snap;
    let handled = true;
    if (key === " ") {
      if (!e.repeat) {
        if (s.playing) {
          spaceHold = null;
          s.preview.pause();
        } else if (!spaceHold) {
          spaceHold = { returnTime: s.time, downAt: performance.now() };
          s.preview.play();
        }
      }
    } else if (ctrl && key === "z" && !e.shiftKey) s.undo();
    else if (ctrl && (key === "y" || (key === "z" && e.shiftKey))) s.redo();
    else if (ctrl && key === "a") s.selection = new Set();
    else if (ctrl && key === "c") s.copySelected();
    else if (ctrl && key === "v" && e.shiftKey && s.mode === "lights")
      s.pasteIntoLane();
    else if (ctrl && key === "v") s.paste();
    else if (ctrl && key === "s") s.download();
    else if (ctrl && key === "w") {
      // Prevent accidental tab close when possible (installed PWA / fullscreen).
    } else if (key === "delete" || key === "backspace") s.removeSelected();
    else if (key === "escape") {
      s.selection = new Set();
      s.pendingHead = null;
    } else if (
      key === "arrowleft" ||
      key === "arrowright" ||
      key === "arrowup" ||
      key === "arrowdown"
    ) {
      if (ctrl) {
        const dx = key === "arrowleft" ? -1 : key === "arrowright" ? 1 : 0;
        const dy = key === "arrowup" ? 1 : key === "arrowdown" ? -1 : 0;
        if (s.selection.size) s.nudgeSelected(dx, dy);
      } else if (key === "arrowleft" || key === "arrowright") {
        const sign = key === "arrowleft" ? -1 : 1;
        s.seekBeat(s.snapBeat(s.beat + sign * step));
      } else {
        s.seekBeat(Math.round(s.beat) + (key === "arrowup" ? 1 : -1));
      }
    } else if (key === "pageup" || key === "pagedown")
      s.seekBeat(Math.round(s.beat) + (key === "pageup" ? 4 : -4));
    else if (key === "home") s.seek(0);
    else if (key === "," || key === ".") s.song.seekSound(key === "." ? 1 : -1);
    else if (key === "[" || key === "]") s.stepSnap(key === "]" ? 1 : -1);
    else if (ctrl) handled = false;
    else if (s.mode === "notes" && key in TOOL_KEYS) {
      s.tool = TOOL_KEYS[key];
      s.pendingHead = null;
    } else if (s.mode === "notes" && !e.altKey && key === "f") {
      if (!e.repeat) s.pressDotKey();
    } else if (s.mode === "notes" && !e.altKey && CARDINAL_KEYS.has(key)) {
      clearChordRelease();
      heldDirs.add(key);
      if (!e.repeat) s.setDirection(directionForHeld(key), 0);
    } else if (s.mode === "notes" && !e.altKey && key in DIRECTION_KEYS)
      s.setDirection(DIRECTION_KEYS[key], 0);
    else if (s.mode === "notes" && key === "m") s.mirrorSelected();
    else if (s.mode === "lights" && (key === "j" || key === "k"))
      seekKey(s, key === "k" ? 1 : -1);
    else if (s.mode === "lights" && key === "i") {
      const group = pickedGroup(s);
      if (!group) s.status = "Pick a lane first: click its name.";
      else if (e.altKey) removeKeysAt(s, group, null);
      else insertKeys(s, group);
    } else if (key === "t" && !e.altKey) panes.toggleTimeline();
    else if (key === "n" && !e.altKey) panes.toggleSide();
    else if (key === "f1") s.mode = "notes";
    else if (key === "f2") s.mode = "lights";
    else if (key === "f3") s.mode = "timing";
    else if (key === "f4") s.mode = "info";
    else if (key === "f5") s.mode = "environment";
    else handled = false;
    if (handled) e.preventDefault();
  }

  function onKeyUp(e: KeyboardEvent) {
    const key = e.key.toLowerCase();
    if (heldDirs.delete(key)) {
      clearChordRelease();
      if (heldDirs.size > 0 && s.mode === "notes" && s.editor) {
        chordReleaseTimer = setTimeout(() => {
          chordReleaseTimer = null;
          if (heldDirs.size > 0 && s.mode === "notes" && s.editor) {
            s.setDirection(directionForHeld(), 0);
          }
        }, CHORD_RELEASE_MS);
      }
    }
    if (key === " ") releaseSpace();
  }

  function onBlur() {
    clearChordRelease();
    heldDirs.clear();
    releaseSpace();
  }

  function onWheel(e: WheelEvent) {
    if (!(e.ctrlKey || e.metaKey) || !s.editor || e.defaultPrevented) return;
    e.preventDefault();
    s.stepSnap(e.deltaY < 0 ? 1 : -1, true);
  }

  function onBeforeUnload(e: BeforeUnloadEvent) {
    if (!s.editor) return;
    e.preventDefault();
    e.returnValue = "";
  }

  // on <html>: edit mode stops every key there
  onMount(() => {
    s.preview.attach(view);
    const html = document.documentElement;
    html.addEventListener("keydown", onKey);
    html.addEventListener("keyup", onKeyUp);
    html.addEventListener("wheel", onWheel, { passive: false });
    window.addEventListener("blur", onBlur);
    window.addEventListener("beforeunload", onBeforeUnload);
    return () => {
      html.removeEventListener("keydown", onKey);
      html.removeEventListener("keyup", onKeyUp);
      html.removeEventListener("wheel", onWheel);
      window.removeEventListener("blur", onBlur);
      window.removeEventListener("beforeunload", onBeforeUnload);
      clearChordRelease();
      releaseSpace();
    };
  });
</script>

<div
  class="app"
  class:sideClosed={!panes.sideOpen}
  style:--side-w={`${panes.sideWidth}px`}
>
  <TopBar state={s} {panes} />
  <div class="view" bind:this={view} hidden={!s.editor}>
    {#if s.editor && (!s.previewState.ready || s.previewState.loading)}
      <div class="overlay">3D view loading…</div>
    {/if}
    {#if s.previewState.error}
      <div class="overlay">3D view: {s.previewState.error}</div>
    {/if}
    <Edit3D state={s} />
  </div>
  {#if s.editor}
    {#if panes.sideOpen}
      <div
        class="side-resize"
        role="separator"
        aria-orientation="vertical"
        title="Drag to resize the panel"
        onpointerdown={(e) => resizeDown(e, true)}
        onpointermove={resizeMove}
        onpointerup={resizeUp}
        onpointercancel={resizeUp}
      ></div>
      <aside class="side">
        {#if s.mode === "notes"}
          <NotesPanel state={s} />
        {:else if s.mode === "lights"}
          <LightsPanel state={s} />
        {:else if s.mode === "timing"}
          <TimingPanel state={s} />
        {:else if s.mode === "environment"}
          <EnvPanel state={s} />
        {:else}
          <InfoPanel state={s} />
        {/if}
      </aside>
    {/if}
    {#if panes.timelineOpen && s.mode === "lights"}
      <div
        class="timeline-resize"
        role="separator"
        aria-orientation="horizontal"
        title="Drag to resize the timeline; double-click: its usual height"
        onpointerdown={(e) => resizeDown(e, false)}
        onpointermove={resizeMove}
        onpointerup={resizeUp}
        onpointercancel={resizeUp}
        ondblclick={() => panes.resetTimeline()}
      ></div>
    {/if}
    <Transport state={s} {panes} />
    {#if panes.timelineOpen}
      <Timeline state={s} {panes} />
    {/if}
  {:else}
    <StartScreen state={s} />
  {/if}
</div>
