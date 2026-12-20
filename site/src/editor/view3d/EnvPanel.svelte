<script lang="ts">
  import { untrack } from "svelte";
  import type { EditorState } from "../state/state.svelte.ts";
  import { objectName } from "../labels.ts";
  import { view3dOf } from "./view3d.svelte.ts";
  import { LOOKUPS, SHADERS, SHAPES, type Entry } from "./env-entries.ts";
  import GizmoFields from "./GizmoFields.svelte";
  import type { FieldRow } from "./gizmo.ts";
  import type { Vec3 } from "./math.ts";

  let { state: s }: { state: EditorState } = $props();
  const v = $derived(view3dOf(s));
  const env = $derived(v.env);
  const SHOWN = 300;

  let shape = $state("Cube");
  let shader = $state("Standard");
  let color = $state("#ffffff");
  let query = $state("");
  let idText = $state("");
  let methodText = $state("Exact");

  $effect(() => {
    void s.diffs;
    void s.editor;
    void s.history;
    untrack(() => env.sync());
  });

  const k = (name: string) => env.k(name);
  const MATCH: Record<string, string> = {
    Exact: "exactly",
    Contains: "containing",
    StartsWith: "starting with",
    EndsWith: "ending with",
    Regex: "pattern",
  };
  const entry: Entry | null = $derived(
    env.selected !== null ? (env.entries[env.selected] ?? null) : null,
  );
  const geometry = $derived(entry ? env.geometryOf(entry) : null);

  $effect(() => {
    const e = entry;
    idText = e ? String(e[k("id")] ?? "") : "";
    methodText = e ? String(e[k("lookupMethod")] ?? "Exact") : "Exact";
    env.idPreview = null;
  });

  const typedMatches = $derived.by(() => {
    void env.objectsVersion;
    return entry && !geometry ? env.match(idText, methodText) : null;
  });

  const fields = $derived.by(() => {
    void env.objectsVersion;
    void env.entries;
    return env.fields();
  });
  const local = $derived(env.isLocal(entry));
  const rows: FieldRow[] = $derived(
    fields
      ? [
          {
            label: "Position",
            unit: "m",
            value: fields[0],
            step: 0.1,
          },
          {
            label: "Rotation",
            unit: "°",
            value: fields[1],
            step: 15,
          },
          { label: "Scale", unit: "", value: fields[2], step: 0.1 },
        ]
      : [],
  );

  function label(e: Entry): string {
    const g = env.geometryOf(e);
    if (g) {
      const m = g[k("material")];
      const sh =
        m && typeof m === "object"
          ? (m as Record<string, unknown>)[k("shader")]
          : m;
      return `${g[k("type")]} · ${sh ?? "material"}`;
    }
    return objectName(String(e[k("id")] ?? "?"));
  }

  function flags(e: Entry, i: number): string {
    void env.objectsVersion;
    const out: string[] = [];
    if (!env.geometryOf(e)) {
      const method = String(e[k("lookupMethod")] ?? "Exact");
      if (method !== "Exact") out.push(MATCH[method] ?? method);
      if (env.entries.length <= SHOWN) out.push(`${env.found(i)} found`);
    }
    if (e[k("active")] === false) out.push("hidden");
    if (typeof e[k("duplicate")] === "number")
      out.push(`${e[k("duplicate")]} copies`);
    if (
      ["position", "localPosition", "rotation", "localRotation", "scale"].some(
        (f) => e[k(f)] !== undefined,
      )
    )
      out.push("moved");
    if (e[k("track")] !== undefined) out.push("animated");
    return out.join(" · ");
  }

  function commitId() {
    const i = env.selected;
    env.idPreview = null;
    if (i === null || !entry) return;
    if (
      idText === String(entry[k("id")] ?? "") &&
      methodText === String(entry[k("lookupMethod")] ?? "")
    )
      return;
    env.setEntry(
      i,
      (e) => {
        e[k("id")] = idText;
        e[k("lookupMethod")] = methodText;
      },
      "id changed",
    );
  }

  function previewId() {
    env.idPreview = { id: idText, method: methodText };
  }

  const toHex = (c: unknown) => {
    if (!Array.isArray(c)) return "#ffffff";
    return (
      "#" +
      c
        .slice(0, 3)
        .map((x) =>
          Math.round(Math.max(0, Math.min(1, +x || 0)) * 255)
            .toString(16)
            .padStart(2, "0"),
        )
        .join("")
    );
  };
  const fromHex = (h: string): [number, number, number, number] => [
    parseInt(h.slice(1, 3), 16) / 255,
    parseInt(h.slice(3, 5), 16) / 255,
    parseInt(h.slice(5, 7), 16) / 255,
    1,
  ];

  function material(): Record<string, unknown> | null {
    const m = geometry?.[k("material")];
    return m && typeof m === "object" ? (m as Record<string, unknown>) : null;
  }

  function setGeometry(
    change: (g: Record<string, unknown>) => void,
    what: string,
  ) {
    const i = env.selected;
    if (i === null) return;
    env.setEntry(
      i,
      (e) => {
        const g = JSON.parse(JSON.stringify(e[k("geometry")]));
        change(g);
        e[k("geometry")] = g;
      },
      what,
    );
  }

  const found = $derived.by(() => {
    void env.objectsVersion;
    const q = query.trim().toLowerCase();
    if (!q) return [];
    return env
      .objects()
      .map((o, index) => ({ id: o[0], index }))
      .filter((o) => o.id.toLowerCase().includes(q))
      .slice(0, 40);
  });
</script>

<h2
  title="This difficulty's changes to the environment (Chroma): move, hide, copy and add objects. Pick an object in the 3D view; click again for what is behind it"
>
  Environment changes <span class="ed-hint">{env.entries.length}</span>
</h2>
{#if !v.on}
  <div class="ed-row">
    <button class="settingButton" onclick={() => v.toggle(true)}>
      3D edit <span class="kbd">Tab</span>
    </button>
  </div>
{/if}
{#if env.readOnly}
  <p
    class="ed-hint warn"
    title="The list was written by a script: it is shown and saved exactly as it is. Edit it where it was written"
  >
    Written by a script: kept as it is.
  </p>
{/if}

<ul class="env-list">
  {#each env.entries.slice(0, SHOWN) as e, i (i)}
    <li
      class:on={env.selected === i}
      onmouseenter={() => (env.hoverEntry = i)}
      onmouseleave={() => (env.hoverEntry = null)}
    >
      <button
        class="settingButton"
        onclick={() => env.select(i)}
        title={env.geometryOf(e) ? undefined : String(e[k("id")] ?? "")}
      >
        {i + 1}. {label(e)}
      </button>
      <span class="ed-hint">{flags(e, i)}</span>
    </li>
  {/each}
  {#if env.entries.length > SHOWN}
    <li class="ed-hint">… {env.entries.length - SHOWN} more</li>
  {/if}
</ul>

{#if entry || env.picked}
  <h3
    title={entry
      ? geometry
        ? undefined
        : String(entry[k("id")] ?? "")
      : env.picked?.id}
  >
    {#if entry}{label(entry)}{:else}{objectName(env.picked?.id ?? "")}{/if}
  </h3>
  {#if !entry}
    <p
      class="ed-hint"
      title="Moving, hiding or copying it adds a change that finds it by its name"
    >
      Not changed yet.
    </p>
  {/if}
  {#if entry && !geometry}
    <div class="ed-row">
      <label for="env-id" title="The object's name or path in the environment">
        Name
      </label>
      <input
        id="env-id"
        class="settingField env-id"
        type="text"
        bind:value={idText}
        oninput={previewId}
        onchange={commitId}
        disabled={env.readOnly}
      />
    </div>
    <div class="ed-row">
      <label for="env-method">Match</label>
      <select
        class="settingSelect"
        id="env-method"
        bind:value={methodText}
        onchange={commitId}
        disabled={env.readOnly}
      >
        {#each LOOKUPS as m (m)}<option value={m}>
            {MATCH[m] ?? m}
          </option>{/each}
      </select>
      <span class="ed-hint">
        {#if typedMatches === null}
          not a valid pattern
        {:else}
          finds {typedMatches.length}
          {typedMatches.length === 1 ? "object" : "objects"}
        {/if}
      </span>
    </div>
  {/if}
  {#if geometry}
    <div class="ed-row">
      <label for="env-shape">Shape</label>
      <select
        class="settingSelect"
        id="env-shape"
        value={String(geometry[k("type")] ?? "Cube")}
        disabled={env.readOnly}
        onchange={(e) =>
          setGeometry(
            (g) =>
              (g[k("type")] = (e.currentTarget as HTMLSelectElement).value),
            "shape changed",
          )}
      >
        {#each SHAPES as sh (sh)}<option value={sh}>{sh}</option>{/each}
      </select>
      {#if material()}
        <select
          class="settingSelect"
          value={String(material()![k("shader")] ?? "Standard")}
          disabled={env.readOnly}
          title="Shader"
          onchange={(e) =>
            setGeometry(
              (g) =>
                ((g[k("material")] as Record<string, unknown>)[k("shader")] = (
                  e.currentTarget as HTMLSelectElement
                ).value),
              "shader changed",
            )}
        >
          {#each SHADERS as sh (sh)}<option value={sh}>{sh}</option>{/each}
        </select>
        <input
          type="color"
          value={toHex(material()![k("color")])}
          disabled={env.readOnly}
          title="Color"
          onchange={(e) =>
            setGeometry(
              (g) =>
                ((g[k("material")] as Record<string, unknown>)[k("color")] =
                  fromHex((e.currentTarget as HTMLInputElement).value)),
              "color changed",
            )}
        />
      {:else}
        <span class="ed-hint">material {String(geometry[k("material")])}</span>
      {/if}
    </div>
  {/if}
  {#if entry}
    <div class="ed-row">
      <label>
        <span class="switch">
          <input
            type="checkbox"
            checked={entry[k("active")] !== false}
            disabled={env.readOnly}
            onchange={() => env.toggleHidden()}
          /><span class="slider"></span>
        </span>
        Shown
      </label>
      {#if entry[k("track")] !== undefined}
        <span
          class="ed-hint"
          title={`Moved by the map's animation (track ${String(entry[k("track")])})`}
        >
          animated
        </span>
      {/if}
    </div>
    <div class="ed-row">
      <label
        for="env-copies"
        title="Copies of the object, each changed the same way"
      >
        Copies
      </label>
      <input
        id="env-copies"
        class="settingField short"
        type="number"
        min="0"
        step="1"
        placeholder="none"
        value={typeof entry[k("duplicate")] === "number"
          ? entry[k("duplicate")]
          : ""}
        disabled={env.readOnly}
        onchange={(e) => {
          const raw = (e.currentTarget as HTMLInputElement).value;
          env.setEntry(
            env.selected!,
            (x) => {
              if (raw === "") delete x[k("duplicate")];
              else x[k("duplicate")] = Math.max(0, Math.round(+raw));
            },
            "copies changed",
          );
        }}
      />
    </div>
  {/if}
  {#if fields}
    <div class="ed-row">
      <span
        class="label"
        title="The position and rotation below: in the world, or relative to the object's parent"
      >
        Relative to
      </span>
      <span class="segmented">
        <button
          class:active={!local}
          disabled={env.readOnly}
          onclick={() => env.setLocal(false)}
        >
          World
        </button>
        <button
          class:active={local}
          disabled={env.readOnly}
          onclick={() => env.setLocal(true)}
        >
          Parent
        </button>
      </span>
    </div>
    <GizmoFields
      {rows}
      mode={v.gizmoMode}
      space={v.gizmoSpace}
      onmode={(m) => (v.gizmoMode = m)}
      onspace={(sp) => (v.gizmoSpace = sp)}
      onrow={(i: number, value: Vec3) => env.setField(i, value)}
      disabled={env.readOnly}
    />
  {/if}
  <div class="ed-row">
    <button
      class="settingButton"
      onclick={() => env.toggleHidden()}
      disabled={env.readOnly}
      title="H"
    >
      {entry?.[k("active")] === false ? "Show" : "Hide"}
      <span class="kbd">H</span>
    </button>
    <button
      class="settingButton"
      onclick={() => env.duplicate()}
      disabled={env.readOnly || !fields}
      title="Ctrl+D"
    >
      Duplicate
    </button>
    <button
      class="settingButton"
      onclick={() => env.parent()}
      title="Pick the object it sits under"
    >
      Parent
    </button>
    {#if entry}
      <button
        class="settingButton"
        onclick={() => env.remove(env.selected!)}
        disabled={env.readOnly}
        title="Remove this change: the object goes back to how the environment has it (Del)"
      >
        Remove change
      </button>
    {/if}
  </div>
{/if}

<h3>Add a shape</h3>
<div class="ed-row">
  <select class="settingSelect" bind:value={shape} title="Shape">
    {#each SHAPES as sh (sh)}<option value={sh}>{sh}</option>{/each}
  </select>
  <select class="settingSelect" bind:value={shader} title="Shader">
    {#each SHADERS as sh (sh)}<option value={sh}>{sh}</option>{/each}
  </select>
  <input type="color" bind:value={color} title="Color" />
  <button
    class="settingButton"
    onclick={() => env.addGeometry(shape, shader, fromHex(color))}
    disabled={env.readOnly}
    title="Adds it 3 m in front of the 3D view's camera"
  >
    Add
  </button>
</div>

<h3>Find an object</h3>
<input
  type="search"
  class="settingField env-id"
  placeholder="Part of a name, e.g. Spectrogram"
  bind:value={query}
/>
<ul class="env-list">
  {#each found as o (o.index)}
    <li class:on={env.picked?.index === o.index}>
      <button
        class="settingButton"
        onclick={() => env.pickById(o.id)}
        title={o.id}
      >
        {o.id}
      </button>
    </li>
  {/each}
</ul>
