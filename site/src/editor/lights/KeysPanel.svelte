<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import type { EditorState } from "../state/state.svelte.ts";
  import type { EnvGroup } from "../state/environments.ts";
  import {
    chooseNamed,
    chosenLights,
    clearPending,
    lightChoices,
    pendingFor,
    setPending,
    trackUi,
  } from "./track-ui.svelte.ts";
  import {
    PROP_LABEL,
    spreads,
    type Key,
    type KeyContent,
    type Prop,
    type Transition,
  } from "./keys.ts";
  import { insertKeys, removeKeysAt, setProp } from "./key-edits.ts";
  import {
    keyBeat,
    keysAt,
    propsOf,
    propValue,
    seekKey,
    trackKeys,
    trackValues,
  } from "./track-read.ts";
  import {
    fromMetres,
    lightColorOptions,
    lightGroups,
    partnerGroup,
    toMetres,
    unitOf,
  } from "./groups.ts";
  import Icon from "#lib/Icon.svelte";
  import EaseCurve from "../controls/EaseCurve.svelte";
  import { EASING_IDS, easingName } from "../labels.ts";
  import Swatches from "../controls/Swatches.svelte";
  import { view3dOf } from "../view3d/view3d.svelte.ts";

  let { state: s, group }: { state: EditorState; group: EnvGroup } = $props();

  const beat = $derived(keyBeat(s));
  const values = $derived(trackValues(s, group, beat));
  const keys = $derived(trackKeys(s, group));
  const propList = $derived(propsOf(s, group));
  const chosen = $derived(chosenLights(group.count));
  const pending = $derived(pendingFor(group, beat));
  const partner = $derived(partnerGroup(group, lightGroups(s)));
  const v = $derived(view3dOf(s));

  const choices = $derived.by(() => {
    const list: [string, string][] = lightChoices(group.count).map(
      ([name, label]) => [name, label],
    );
    if (trackUi.lights)
      list.push([
        "picked",
        `lights ${trackUi.lights.map((e) => e + 1).join(", ")} (picked)`,
      ]);
    return list;
  });

  const choose = (name: string) => chooseNamed(name, group.count);

  $effect(() => {
    const id = group.id;
    untrack(() => {
      if (trackUi.lights && trackUi.lightsGroup !== id)
        chooseNamed("all", group.count);
    });
  });
  $effect(() => {
    const at = `${group.id}:${beat}`;
    untrack(() => {
      if (trackUi.pendingAt && trackUi.pendingAt !== at) clearPending();
    });
  });
  onDestroy(clearPending);

  function here(prop: Prop): Key[] {
    return keysAt(keys, beat, prop).filter((k) =>
      k.elements.some((e) => chosen.includes(e)),
    );
  }

  function shown(
    prop: Prop,
    field: "value" | "brightness" | "color" | "strobe",
  ): { value: number | null; text: string } {
    const p = pending[prop]?.[field];
    if (p !== undefined) return { value: +p, text: "" };
    const ks = here(prop).filter(
      (k) => !spreads(k) && k.transition !== "extend",
    );
    const own = [...new Set(ks.map((k) => k[field]))];
    const covered = chosen.every((e) => ks.some((k) => k.elements.includes(e)));
    if (covered && own.length === 1 && own[0] !== undefined)
      return { value: +own[0], text: "" };
    const list = chosen
      .map((e) => values?.elements[e])
      .filter((v) => !!v)
      .map((v) =>
        field === "value"
          ? propValue(v, prop)
          : field === "brightness"
            ? v.on
              ? v.brightness
              : 0
            : field === "color"
              ? v.mix >= 0.5
                ? v.toSlot
                : v.slot
              : v.strobe,
      );
    if (!list.length) return { value: null, text: "" };
    const lo = Math.min(...list);
    const hi = Math.max(...list);
    if (hi - lo < 1e-3) return { value: +lo.toFixed(3), text: "" };
    return {
      value: null,
      text: `${+lo.toFixed(2)} … ${+hi.toFixed(2)}`,
    };
  }

  function change(prop: Prop, patch: KeyContent) {
    if (trackUi.autoKey) setProp(s, group, prop, patch, beat);
    else setPending(group, beat, prop, patch);
  }

  function toggleKey(prop: Prop) {
    if (here(prop).length) removeKeysAt(s, group, prop, beat);
    else if (pending[prop]) setProp(s, group, prop, pending[prop]!, beat);
    else insertKeys(s, group, beat, [prop]);
  }

  const transitionOf = (k: KeyContent) =>
    `${k.transition ?? "ease"}:${k.transition === "ease" || !k.transition ? (k.ease ?? 0) : 0}`;

  function transitionShown(prop: Prop): string {
    const ks = here(prop);
    const all = [...new Set(ks.map(transitionOf))];
    if (all.length === 1) return all[0];
    if (all.length > 1) return "mixed";
    return `${trackUi.transition}:${trackUi.transition === "ease" ? trackUi.ease : 0}`;
  }

  function setTransition(prop: Prop, text: string) {
    const [t, e] = text.split(":");
    const transition = t as Transition;
    const ease = +e;
    trackUi.transition = transition === "extend" ? "ease" : transition;
    trackUi.ease = transition === "ease" ? ease : trackUi.ease;
    if (here(prop).length || trackUi.autoKey)
      change(prop, { transition, ease: transition === "ease" ? ease : -1 });
  }

  const num = (e: Event) => +(e.target as HTMLInputElement).value;
  const unit = (prop: Prop) => unitOf(group, prop).trim();
  function curveOf(text: string): number | "hold" | null {
    const [t, e] = text.split(":");
    return t === "hold" ? "hold" : t === "ease" ? +e : null;
  }
  const swatch = (e: number) => {
    const c = values?.elements[e]?.color;
    if (!c) return "#000";
    const a = Math.max(0, Math.min(1, c[3]));
    const ch = (x: number) => Math.round(Math.max(0, Math.min(1, x * a)) * 255);
    return `rgb(${ch(c[0])},${ch(c[1])},${ch(c[2])})`;
  };
</script>

{#snippet transitionSelect(prop: Prop)}
  {@const shownTransition = transitionShown(prop)}
  <select
    class="settingSelect transition"
    title="How the value arrives at this key"
    value={shownTransition}
    onchange={(e) => setTransition(prop, (e.target as HTMLSelectElement).value)}
  >
    {#if shownTransition === "mixed"}
      <option value="mixed" disabled>mixed</option>
    {/if}
    <option value="hold:0">{prop === "color" ? "instant" : "hold"}</option>
    {#if prop === "color"}
      <option value="ease:0">fade</option>
    {:else}
      {#each EASING_IDS.filter((id) => id >= 0) as id (id)}
        <option value={`ease:${id}`}>{easingName(id)}</option>
      {/each}
    {/if}
    <option value="extend:0">keep previous</option>
  </select>
  {#if prop !== "color"}<EaseCurve ease={curveOf(shownTransition)} />{/if}
{/snippet}

<div class="keys">
  <div
    class="ed-row"
    title="The values as the game computes them at the cursor (snapped). ◆: a key here"
  >
    <h2 class="keys-head">{group.name}</h2>
    <span class="ed-hint">at beat {+beat.toFixed(3)}</span>
  </div>
  {#if group.count > 1}
    <div class="ed-row">
      <label for="k-el" title="The lights that keys and changes go to">
        Lights
      </label>
      <select
        class="settingSelect"
        id="k-el"
        value={trackUi.choice}
        onchange={(e) => choose((e.target as HTMLSelectElement).value)}
      >
        {#each choices as [name, label] (name)}
          <option value={name}>{label}</option>
        {/each}
      </select>
      <span class="ed-hint">of {group.count}</span>
    </div>
  {/if}
  {#if v.on}
    <div class="ed-row">
      <span class="label">3D</span>
      <span
        class="segmented"
        title="Click a light to pick it, Shift+click adds. Ctrl snaps 15° / 0.1 m"
      >
        <button
          class:active={v.lights.mode === "rotate"}
          onclick={() => (v.lights.mode = "rotate")}
          title="The rings turn the lights on their group's axes (E)"
        >
          Rotate <span class="kbd">E</span>
        </button>
        <button
          class:active={v.lights.mode === "translate"}
          onclick={() => (v.lights.mode = "translate")}
          title="The arrows move the lights on their group's axes (W)"
        >
          Move <span class="kbd">W</span>
        </button>
      </span>
    </div>
  {/if}

  <div class="props">
    {#each propList as prop (prop)}
      {@const keyed = here(prop)}
      {@const isPending = !!pending[prop]}
      <button
        class="key"
        class:on={keyed.length > 0}
        class:pending={isPending}
        title={keyed.length
          ? `Delete the ${PROP_LABEL[prop]} key here`
          : isPending
            ? "Key the typed value here"
            : `Key the current ${PROP_LABEL[prop]} here`}
        onclick={() => toggleKey(prop)}
      >
        {keyed.length ? "◆" : "◇"}
      </button>
      <span class="name">{PROP_LABEL[prop]}</span>
      <div class="vals">
        {#if prop === "color"}
          {@const slot = shown(prop, "color")}
          {@const bright = shown(prop, "brightness")}
          <Swatches
            options={lightColorOptions(s)}
            value={slot.value}
            onchange={(color) => change(prop, { color })}
            label="Color"
          />
          <label title="0: off, 1: full">
            Brightness <input
              class="settingField short"
              type="number"
              step="0.1"
              min="0"
              value={bright.value ?? ""}
              placeholder={bright.text}
              class:mixed={bright.value === null}
              onchange={(e) => change(prop, { brightness: num(e) })}
            />
          </label>
        {:else}
          {@const v = shown(prop, "value")}
          <input
            class="settingField"
            type="number"
            step={prop.startsWith("rotation") ? 5 : 0.1}
            value={v.value === null
              ? ""
              : +toMetres(group, prop, v.value).toFixed(4)}
            placeholder={v.text}
            class:mixed={v.value === null}
            onchange={(e) =>
              change(prop, {
                value: +fromMetres(group, prop, num(e)).toFixed(4),
              })}
          />
          <span class="unit">{unit(prop)}</span>
          {@render transitionSelect(prop)}
        {/if}
      </div>
      <div class="more">
        {#if prop === "color"}
          {@const strobe = shown(prop, "strobe")}
          {@render transitionSelect(prop)}
          <label title="Flashes per beat; 0: none">
            Strobe <input
              type="number"
              step="1"
              min="0"
              class="settingField short"
              value={strobe.value ?? ""}
              placeholder={strobe.text}
              class:mixed={strobe.value === null}
              onchange={(e) => change(prop, { strobe: Math.round(num(e)) })}
            />
          </label>
          <span class="lights">
            {#each chosen.slice(0, 48) as e (e)}
              <span style:background={swatch(e)} title={`light ${e + 1}`}
              ></span>
            {/each}
          </span>
        {:else if prop.startsWith("rotation")}
          <label title="Extra full turns on the way to this key">
            Loops <input
              type="number"
              min="0"
              class="settingField short"
              disabled={!keyed.length}
              value={keyed[0]?.loops ?? 0}
              onchange={(e) => change(prop, { loops: num(e) })}
            />
          </label>
          <select
            class="settingSelect"
            title="Which way it turns to this key"
            disabled={!keyed.length}
            value={keyed[0]?.direction ?? 0}
            onchange={(e) =>
              change(prop, {
                direction: +(e.target as HTMLSelectElement).value,
              })}
          >
            <option value={0}>shortest way</option>
            <option value={1}>clockwise</option>
            <option value={2}>counter-clockwise</option>
          </select>
        {/if}
      </div>
    {/each}
  </div>

  <div class="ed-row">
    <button
      class="settingButton"
      onclick={() => insertKeys(s, group, beat)}
      title="Key every animated value here (I)"
    >
      Insert keys
    </button>
    <button
      class="settingButton"
      onclick={() => removeKeysAt(s, group, null, beat)}
      title="Delete every key here (Alt+I)"
    >
      Delete keys
    </button>
    <button
      class="settingButton iconButton"
      onclick={() => seekKey(s, -1)}
      title="Previous key (J)"
      aria-label="Previous key"
    >
      <Icon name="step-backward" />
    </button>
    <button
      class="settingButton iconButton"
      onclick={() => seekKey(s, 1)}
      title="Next key (K)"
      aria-label="Next key"
    >
      <Icon name="step-forward" />
    </button>
  </div>
  <div class="ed-row">
    <label title="A changed value is keyed at the cursor">
      <span class="switch">
        <input type="checkbox" bind:checked={trackUi.autoKey} /><span
          class="slider"
        ></span>
      </span> Auto-key
    </label>
    {#if partner}
      <label
        title="Keys go to the group on the other side too, with the same values"
      >
        <span class="switch">
          <input type="checkbox" bind:checked={s.mirrorLights} /><span
            class="slider"
          ></span>
        </span>
        Also {partner.name}
      </label>
    {/if}
  </div>
</div>
