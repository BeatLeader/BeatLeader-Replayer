<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import type { EditorState } from "../state/state.svelte.ts";
  import type { EnvGroup } from "../state/environments.ts";
  import EaseCurve from "../controls/EaseCurve.svelte";
  import { easingName } from "../labels.ts";
  import {
    ALL,
    LIGHT_KINDS,
    refKey,
    type Key,
    type KeyRef,
    type Order,
    type Spread,
    type SpreadPatch,
  } from "./keys.ts";
  import { filterElements, lightGroups, limitsOf } from "./groups.ts";
  import { lightChoices } from "./track-ui.svelte.ts";
  import { partnerKeys } from "./key-edits.ts";
  import { trackKeys } from "./track-read.ts";
  import { editorClass } from "../wasm.ts";

  let {
    state: s,
    keys,
  }: { state: EditorState; keys: { group: EnvGroup; key: Key }[] } = $props();

  // the distribution easings the game reads; others ease linearly
  const FAN_EASES = [
    0, 1, 2, 3, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30,
  ];
  const ORDERS: [Order, string, string][] = [
    ["forward", "Forward", "From the first light to the last"],
    ["backward", "Backward", "From the last light to the first"],
    ["shuffled", "Shuffled", "In a random order"],
  ];

  const boxId = (k: KeyRef) => `${k.kind}:${k.id}:${k.box}`;
  const boxes = $derived.by(() => {
    const seen = new Map<string, { group: EnvGroup; key: Key }>();
    for (const k of keys)
      if (!seen.has(boxId(k.key))) seen.set(boxId(k.key), k);
    return [...seen.values()];
  });
  const group = $derived(boxes[0].group);
  const oneGroup = $derived(boxes.every((b) => b.group.id === group.id));
  const prop = $derived(
    boxes.every((b) => b.key.prop === boxes[0].key.prop)
      ? boxes[0].key.prop
      : null,
  );

  function same<T>(get: (v: Spread) => T): T | null {
    const first = get(boxes[0].key.spread);
    return boxes.every((b) => get(b.key.spread) === first) ? first : null;
  }

  const others = $derived.by(() => {
    const ids = new Set(boxes.map((b) => boxId(b.key)));
    const chosen = new Set(keys.map((k) => refKey(k.key)));
    const beats = new Set<number>();
    let n = 0;
    for (const g of new Set(boxes.map((b) => b.group)))
      for (const k of trackKeys(s, g))
        if (ids.has(boxId(k)) && !chosen.has(refKey(k))) {
          n++;
          beats.add(+k.beat.toFixed(3));
        }
    return { n, beats: [...beats].sort((a, b) => a - b) };
  });

  const lightsChoice = $derived.by(() => {
    if (!oneGroup) return null;
    const sets = boxes.map((b) => b.key.elements.join(","));
    if (sets.some((x) => x !== sets[0])) return null;
    const c = boxes[0].key.filter.c ?? 0;
    const named = lightChoices(group.count).find(
      ([, , f]) =>
        filterElements({ ...(f ?? ALL), c }, group.count).join(",") === sets[0],
    );
    return named ? named[0] : "custom";
  });
  const customLights = $derived(
    `lights ${boxes[0].key.elements.map((e) => e + 1).join(", ")}`,
  );

  const fanScale = $derived.by(() => {
    if (!prop?.startsWith("translation")) return 1;
    const l = limitsOf(group, prop);
    return l ? (l[1] - l[0]) / 2 : 1;
  });
  const fanUnit = $derived(
    !prop
      ? ""
      : prop === "color"
        ? ""
        : prop.startsWith("rotation")
          ? "°"
          : prop.startsWith("translation")
            ? "m"
            : "",
  );
  const fanName = $derived(
    prop === "color"
      ? "brightness"
      : prop?.startsWith("rotation")
        ? "angle"
        : prop?.startsWith("translation")
          ? "distance"
          : "value",
  );

  function edit(patch: SpreadPatch) {
    const refs = keys.map(({ key: { kind, id, box, event } }) => ({
      kind,
      id,
      box,
      event,
    }));
    const all = [...refs, ...partnerKeys(s, refs)];
    const counts = new Map(lightGroups(s).map((g) => [g.id, g.count]));
    const byGroup = new Map<number, KeyRef[]>();
    for (const r of all) {
      const g = s.find(r.kind, r.id)?.g;
      if (g !== undefined) byGroup.set(g, [...(byGroup.get(g) ?? []), r]);
    }
    s.edit(
      "Change spread",
      (e) => {
        for (const [g, list] of byGroup)
          e.setSpread(
            JSON.stringify(list),
            counts.get(g) ?? 1,
            JSON.stringify(patch),
          );
      },
      LIGHT_KINDS,
    );
  }

  const num = (e: Event) => +(e.target as HTMLInputElement).value;
  const checked = (e: Event) => (e.target as HTMLInputElement).checked;
  const seed = () => Math.floor(Math.random() * 65536);

  function setLights(name: string) {
    const f = lightChoices(group.count).find((c) => c[0] === name)?.[2] ?? ALL;
    edit({ lights: { f: f.f, p: f.p, t: f.t } });
  }

  const strip = $derived.by(() => {
    if (boxes.length !== 1) return null;
    const { key, group: g } = boxes[0];
    if (key.kind === "fx") return null;
    const box = (s.find(key.kind, key.id)?.e as unknown[] | undefined)?.[
      key.box
    ];
    if (!box) return null;
    let flat: Float32Array;
    try {
      flat = editorClass().boxPreview(key.kind, JSON.stringify(box), g.count);
    } catch {
      return null;
    }
    const cells: ({ delay: number; value: number } | null)[] = Array(
      g.count,
    ).fill(null);
    let last = 0;
    for (let i = 0; i + 2 < flat.length; i += 3) {
      cells[flat[i]] = { delay: flat[i + 1], value: flat[i + 2] };
      last = Math.max(last, flat[i + 1]);
    }
    return { cells, last };
  });
  const fmt = (v: number) => +v.toFixed(3);
  function cellTitle(i: number, c: { delay: number; value: number } | null) {
    if (!c) return `Light ${i + 1}: not taken`;
    const parts = [`Light ${i + 1}`];
    if (c.delay) parts.push(`starts ${fmt(c.delay)} beats later`);
    if (c.value)
      parts.push(
        `${c.value > 0 ? "+" : ""}${fmt(c.value * fanScale)}${fanUnit} ${fanName}`,
      );
    return parts.join(" · ");
  }
</script>

{#snippet perLight(value: boolean | null, set: (v: boolean) => void)}
  <span class="segmented">
    <button
      class:active={value === false}
      onclick={() => set(false)}
      title="The amount reaches the last light"
    >
      In total
    </button>
    <button
      class:active={value === true}
      onclick={() => set(true)}
      title="The amount is added from one light to the next"
    >
      Per light
    </button>
  </span>
{/snippet}

<div class="spread">
  {#if strip}
    <div class="strip-lights" aria-hidden="true">
      {#each strip.cells as c, i (i)}
        <span
          class:on={!!c}
          style:opacity={c && strip.last
            ? 1 - (0.65 * c.delay) / strip.last
            : null}
          title={cellTitle(i, c)}
        ></span>
      {/each}
    </div>
  {/if}

  {#if oneGroup}
    <div class="ed-row">
      <label for="sp-lights">Lights</label>
      <select
        class="settingSelect"
        id="sp-lights"
        class:mixed={lightsChoice === null}
        value={lightsChoice ?? ""}
        onchange={(e) => setLights((e.target as HTMLSelectElement).value)}
      >
        {#if lightsChoice === null}<option value="" disabled>mixed</option>{/if}
        {#if lightsChoice === "custom"}<option value="custom" disabled>
            {customLights}
          </option>{/if}
        {#each lightChoices(group.count) as [name, label] (name)}
          <option value={name}>{label}</option>
        {/each}
      </select>
    </div>
  {/if}

  <div class="ed-row">
    <span class="label">Order</span>
    <span class="segmented">
      {#each ORDERS as [order, label, help] (order)}
        <button
          class:active={same((v) => v.order) === order}
          onclick={() =>
            edit(order === "shuffled" ? { order, seed: seed() } : { order })}
          title={help}
        >
          {label}
        </button>
      {/each}
    </span>
    {#if same((v) => v.order) === "shuffled"}
      <button
        class="settingButton iconButton"
        onclick={() => edit({ seed: seed() })}
        title="Shuffle again"
        aria-label="Shuffle again"
      >
        <Icon name="rotate-right" />
      </button>
    {/if}
  </div>

  <div class="ed-row">
    <label
      for="sp-blocks"
      title="The lights go in this many blocks, each acting as one light. Empty: each light alone"
    >
      Blocks
    </label>
    <input
      class="settingField short"
      id="sp-blocks"
      type="number"
      min="0"
      max={group.count}
      step="1"
      value={same((v) => v.blocks) || ""}
      placeholder={same((v) => v.blocks) === 0 ? "none" : ""}
      class:mixed={same((v) => v.blocks) === null}
      onchange={(e) => edit({ blocks: Math.max(0, Math.round(num(e))) })}
    />
  </div>

  <div class="ed-row">
    <label
      for="sp-share"
      title="Only this share of the lights takes part (rounded up)"
    >
      Use
    </label>
    <input
      class="settingField short"
      id="sp-share"
      type="number"
      min="1"
      max="100"
      step="5"
      value={same((v) => Math.round(v.share * 100)) ?? ""}
      class:mixed={same((v) => v.share) === null}
      onchange={(e) =>
        edit({ share: Math.max(0.01, Math.min(1, num(e) / 100)) })}
    />
    <span>% of them</span>
    {#if same((v) => v.share) !== 1}
      {#if same((v) => v.order) !== "shuffled"}
        <label title="Pick the lights at random, not the first ones">
          <span class="switch">
            <input
              type="checkbox"
              checked={same((v) => v.pickRandom) ?? false}
              class:mixed={same((v) => v.pickRandom) === null}
              onchange={(e) => edit({ pickRandom: checked(e) })}
            /><span class="slider"></span>
          </span>
          at random
        </label>
      {/if}
      <label
        title="The chase and the fan count only the lights in use, with no gaps for the others"
      >
        <span class="switch">
          <input
            type="checkbox"
            checked={same((v) => v.closeGaps) ?? false}
            class:mixed={same((v) => v.closeGaps) === null}
            onchange={(e) => edit({ closeGaps: checked(e) })}
          /><span class="slider"></span>
        </span>
        close gaps
      </label>
    {/if}
  </div>

  <div class="ed-row">
    <label
      for="sp-chase"
      title="Each light starts its keys later than the one before. 0: all at once"
    >
      Chase
    </label>
    <input
      class="settingField short"
      id="sp-chase"
      type="number"
      min="0"
      step="0.25"
      value={same((v) => v.chase) ?? ""}
      class:mixed={same((v) => v.chase) === null}
      onchange={(e) => edit({ chase: Math.max(0, num(e)) })}
    />
    <span>beats</span>
    {@render perLight(
      same((v) => v.chasePerLight),
      (v) => edit({ chasePerLight: v }),
    )}
  </div>

  {#if prop}
    <div class="ed-row">
      <label
        for="sp-fan"
        title={`Each light gets more ${fanName} than the one before, on top of its keys' values. 0: all the same`}
      >
        Fan
      </label>
      <input
        class="settingField short"
        id="sp-fan"
        type="number"
        step={prop === "color" ? 0.1 : prop.startsWith("rotation") ? 5 : 0.1}
        value={same((v) => +(v.fan * fanScale).toFixed(4)) ?? ""}
        class:mixed={same((v) => v.fan) === null}
        onchange={(e) => edit({ fan: num(e) / fanScale })}
      />
      <span>{fanUnit || fanName}</span>
      {@render perLight(
        same((v) => v.fanPerLight),
        (v) => edit({ fanPerLight: v }),
      )}
    </div>
    {#if same((v) => v.fan) !== 0}
      <div class="ed-row">
        <span class="label"></span>
        <select
          class="settingSelect"
          title="How the fan grows across the lights"
          value={same((v) => (FAN_EASES.includes(v.fanEase) ? v.fanEase : 0)) ??
            ""}
          onchange={(e) =>
            edit({ fanEase: +(e.target as HTMLSelectElement).value })}
        >
          {#if same( (v) => (FAN_EASES.includes(v.fanEase) ? v.fanEase : 0) ) === null}
            <option value="" disabled>mixed</option>
          {/if}
          {#each FAN_EASES as id (id)}
            <option value={id}>{easingName(id)}</option>
          {/each}
        </select>
        <EaseCurve
          ease={same((v) => (FAN_EASES.includes(v.fanEase) ? v.fanEase : 0))}
        />
        <label
          title="Off: the first key sets every light the same and the fan starts at the next key"
        >
          <span class="switch">
            <input
              type="checkbox"
              checked={same((v) => v.fanFirst) ?? false}
              class:mixed={same((v) => v.fanFirst) === null}
              onchange={(e) => edit({ fanFirst: checked(e) })}
            /><span class="slider"></span>
          </span>
          from the first key
        </label>
      </div>
    {/if}
  {/if}

  {#if boxes.every((b) => b.key.spread.flip !== null)}
    <div class="ed-row">
      <label
        title="Turns or moves the other way: every value of these keys reversed"
      >
        <span class="switch">
          <input
            type="checkbox"
            checked={same((v) => v.flip) ?? false}
            class:mixed={same((v) => v.flip) === null}
            onchange={(e) => edit({ flip: checked(e) })}
          /><span class="slider"></span>
        </span>
        Reversed
      </label>
    </div>
  {/if}

  {#if others.n}
    <p class="ed-hint" title="These keys share their lights and spread">
      Also changes {others.n} other key{others.n === 1 ? "" : "s"} (beat{others
        .beats.length === 1
        ? ""
        : "s"}
      {others.beats.slice(0, 8).join(", ")}{others.beats.length > 8
        ? "…"
        : ""}).
    </p>
  {/if}
</div>
