<script lang="ts">
  import {
    coverage,
    formatValue,
    listSpec,
    newRegion,
    token,
    viewOf,
    type HsvItem,
  } from "../../../app/hud/hsv-edit.ts";
  import RegionBar from "./RegionBar.svelte";
  import RegionEditor from "./RegionEditor.svelte";
  import type { EditSession } from "./session.svelte.ts";

  interface Props {
    session: EditSession;
    key: string;
  }

  // A judgment list's regions: the bar over the replay's cuts, the selected region's editor.
  let { session, key }: Props = $props();

  const spec = $derived(listSpec(key));
  const viewState = $derived(session.view);
  // zoomed in until the viewer asks for the whole range
  const zoom = $derived(viewState.zoom[key] ?? true);

  const list = $derived(
    Array.isArray(session.json[key]) ? (session.json[key] as HsvItem[]) : null,
  );
  const stats = $derived(session.stats);
  const values = $derived(
    stats.state === "ready"
      ? stats.cuts
          .filter((cut) => spec.cuts.includes(cut.gameplay))
          .map((cut) => cut[spec.value])
      : null,
  );
  const range = $derived(list ? viewOf(key, list, values, zoom) : null);
  const selected = $derived.by(() => {
    const index = viewState.regions[key];
    if (!list) return -1;
    return index === undefined || index >= list.length
      ? list.length
        ? 0
        : -1
      : index;
  });
  const note = $derived(list ? coverage(list, spec.min, spec.colored) : null);
  const what = $derived(
    spec.gameplay === "chainHead" ? "chain head cuts" : "cuts",
  );
  const below = $derived(
    range && range.zoomed && values
      ? values.filter((value) => value < range.min).length
      : 0,
  );

  function change(next: HsvItem[]) {
    session.json[key] = next;
    session.commit();
  }

  function leaveOut() {
    delete session.json[key];
    session.commit();
  }
</script>

<div class="hsvSection">
  <div class="hsvSectionHead">
    <h4>{spec.title}</h4>
    <span class="hsvFaint">{spec.hint}</span>{#if range && range.zoomable}
      {@const zoomed = range.zoomed}
      <button
        class="hsvStyle hsvZoom"
        title={zoomed
          ? `Show the whole range ${formatValue(key, spec.min)}-${formatValue(key, spec.max)}`
          : "Zoom in on the regions"}
        onclick={() => (viewState.zoom[key] = !zoomed)}
      >
        {zoomed ? "Whole range" : "Zoom in"}
      </button>
    {/if}
  </div>
  {#if !list || !range}
    <p class="hint">
      {spec.colored
        ? "No regions."
        : `Left out: the “${token(spec.token!)?.label}” part shows nothing.`}
    </p>
    {#if !session.readOnly}<button
        class="settingButton"
        onclick={() => change([newRegion(key)])}
      >
        Add regions
      </button>{/if}
  {:else}
    <RegionBar
      {session}
      {key}
      {list}
      {values}
      view={range}
      {selected}
      onselect={(index) => (viewState.regions[key] = index)}
      onchange={change}
    />
    {#if note}<p class="hint">{note}</p>{/if}
    {#if stats.state === "ready" && values}
      <p class="hint">
        {values.length
          ? `Above the bar: this replay’s ${values.length} ${what}; each region shows how many fall in it${below ? ` (${below} below ${formatValue(key, range.min)}, off the zoomed bar)` : ""}.`
          : `This replay has no ${what} to show.`}
      </p>
    {:else if stats.state === "pending"}
      <p class="hint">Counting this replay’s cuts...</p>
    {/if}
    {#if !session.readOnly && !list.length}<button
        class="settingButton"
        onclick={() => change([...list, newRegion(key)])}
      >
        Add a region
      </button>{/if}
    <div>
      {#if list[selected]}<RegionEditor {session} {key} index={selected} />{/if}
    </div>
    {#if !session.readOnly && !spec.colored}<button
        class="settingButton hsvLeave"
        title="The part then shows nothing"
        onclick={leaveOut}
      >
        Leave this part out
      </button>{/if}
  {/if}
</div>
