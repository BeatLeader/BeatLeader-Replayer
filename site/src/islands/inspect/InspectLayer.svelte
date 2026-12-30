<script lang="ts">
  import { on } from "svelte/events";
  import Icon from "#lib/Icon.svelte";
  import { setIcons, type IconPaths } from "#lib/icons.ts";
  import CompareTab from "./CompareTab.svelte";
  import CutsTab from "./CutsTab.svelte";
  import FindingsTab from "./FindingsTab.svelte";
  import type { InspectTool, Tab } from "./inspect.svelte.ts";
  import ViewTab from "./ViewTab.svelte";

  interface Props {
    tool: InspectTool;
    icons: IconPaths;
  }

  let { tool, icons }: Props = $props();

  setIcons(() => icons);

  const tabs = $derived.by((): [Tab, string][] => [
    ...(tool.ghosts.length ? [["compare", "Compare"] as [Tab, string]] : []),
    ...(tool.findings.length
      ? [["findings", "Findings"] as [Tab, string]]
      : []),
    ["cuts", "Cuts"],
    ["view", "View"],
  ]);

  // the flat view's pointers: one moves or turns, two zoom
  const pointers = new Map<number, [number, number]>();
  let turning = false;

  function down(event: PointerEvent) {
    event.preventDefault();
    (event.currentTarget as Element).setPointerCapture(event.pointerId);
    pointers.set(event.pointerId, [event.clientX, event.clientY]);
    turning = event.button === 2 || event.shiftKey;
  }

  const spread = () => {
    const [a, b] = [...pointers.values()];
    return Math.hypot(a[0] - b[0], a[1] - b[1]) || 1;
  };

  function move(event: PointerEvent) {
    const from = pointers.get(event.pointerId);
    if (!from) return;
    const before = pointers.size === 2 ? spread() : 0;
    pointers.set(event.pointerId, [event.clientX, event.clientY]);
    const [dx, dy] = [event.clientX - from[0], event.clientY - from[1]];
    const height = (event.currentTarget as Element).clientHeight;
    if (before) {
      tool.zoom(before / spread());
      tool.pan(dx / 2, dy / 2, height);
    } else if (turning) tool.turn(dx, dy);
    else tool.pan(dx, dy, height);
  }

  function up(event: PointerEvent) {
    pointers.delete(event.pointerId);
  }

  function wheel(event: WheelEvent) {
    event.preventDefault();
    const box = (event.currentTarget as Element).getBoundingClientRect();
    tool.zoom(
      Math.exp(Math.max(-100, Math.min(100, event.deltaY)) * 0.0022),
      (event.clientX - box.left - box.width / 2) / box.height,
      (event.clientY - box.top - box.height / 2) / box.height,
    );
  }

  const typing = (event: KeyboardEvent) =>
    event.target instanceof Element &&
    !!event.target.closest("input:not([type=range]), select, textarea");

  function key(event: KeyboardEvent) {
    if (!tool.open || typing(event) || event.ctrlKey || event.metaKey) return;
    if (event.key === "PageDown") tool.step(1);
    else if (event.key === "PageUp") tool.step(-1);
    else if (event.key === "]") tool.stepFrame(1);
    else if (event.key === "[") tool.stepFrame(-1);
    else return;
    event.preventDefault();
  }
</script>

<svelte:window onkeydown={key} />
{#if tool.open && tool.view}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="inspectLayer"
    onpointerdown={down}
    onpointermove={move}
    onpointerup={up}
    onpointercancel={up}
    oncontextmenu={(event) => event.preventDefault()}
    {@attach (node) => on(node, "wheel", wheel, { passive: false })}
  ></div>
{/if}
{#if tool.open}
  <aside
    class={["inspectPanel", tool.collapsed && "collapsed"]}
    aria-label="Inspect"
  >
    <header>
      <h2><Icon name="arrow-pointer" />Inspect</h2>
      <button
        type="button"
        class="iconButton"
        title="Previous recorded frame ([)"
        onclick={() => tool.stepFrame(-1)}
      >
        <Icon name="step-backward" />
      </button>
      <button
        type="button"
        class="iconButton"
        title="Next recorded frame (])"
        onclick={() => tool.stepFrame(1)}
      >
        <Icon name="step-forward" />
      </button>
      <button
        type="button"
        class="iconButton"
        title={tool.collapsed ? "Show the panel" : "Hide the panel"}
        aria-expanded={!tool.collapsed}
        onclick={() => (tool.collapsed = !tool.collapsed)}
      >
        <Icon name={tool.collapsed ? "maximize" : "minimize"} />
      </button>
      <button
        type="button"
        class="iconButton"
        title="Close"
        onclick={() => tool.close()}
      >
        <Icon name="xmark" />
      </button>
    </header>
    {#if !tool.collapsed}
      {#if tool.inspected?.title}<p class="inspectTitle">
          {tool.inspected.title}
        </p>{/if}
      <div
        class="segmented renderChoice inspectTabs"
        role="group"
        aria-label="Inspect"
      >
        {#each tabs as [tab, label] (tab)}<button
            type="button"
            class={[tool.tab === tab && "active"]}
            aria-pressed={tool.tab === tab}
            onclick={() => (tool.tab = tab)}
          >
            {label}
          </button>{/each}
      </div>
      {#if tool.tab === "findings"}<FindingsTab {tool} />
      {:else if tool.tab === "compare"}<CompareTab {tool} />
      {:else if tool.tab === "view"}<ViewTab {tool} />
      {:else}<CutsTab {tool} />{/if}
    {/if}
  </aside>
{/if}
