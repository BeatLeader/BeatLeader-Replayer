<script lang="ts">
  import type { Snippet } from "svelte";
  import Icon from "#lib/Icon.svelte";
  import { MAX_BYTES } from "../../../app/hud/hit-score-configs.svelte.ts";
  import * as hsv from "../../../app/hud/hsv-config.ts";
  import {
    DISPLAY_MODES,
    FORM_LISTS,
    colorAlpha,
    colorRgb,
    displayMode,
    formNumber,
    listAdd,
    listEnable,
    listRemove,
    listUp,
    newChainLink,
    numberOrZero,
    toHex,
    vector,
    vectorSet,
    vectorToggle,
    type FormList,
    type HsvItem,
    type HsvJson,
  } from "../../../app/hud/hsv-edit.ts";
  import { shownValue, type EditSession } from "./session.svelte.ts";

  interface Props {
    session: EditSession;
  }

  // Every field by its HSV name and the raw JSON.
  let { session }: Props = $props();

  const readOnly = $derived(session.readOnly);
  const lists = Object.fromEntries(FORM_LISTS.map((list) => [list.key, list]));
  const SAMPLES: [
    gameplay: string,
    before: number,
    center: number,
    after: number,
    max: number,
    label: string,
  ][] = [
    ["normal", 70, 15, 30, 115, "115"],
    ["normal", 70, 12, 28, 115, "110"],
    ["normal", 64, 10, 30, 115, "104"],
    ["normal", 50, 8, 20, 115, "78"],
    ["chainHead", 70, 15, 0, 85, "chain head 85"],
    ["chainLink", 0, 0, 0, 20, "chain link"],
  ];
  const AXES = ["x", "y", "z"];

  const json = $derived(session.json);
  const status = $derived(hsv.loadConfig(json));
  const size = $derived(new TextEncoder().encode(JSON.stringify(json)).length);
  const samples = $derived.by(() => {
    const config = status.config;
    if (!config) return [];
    return SAMPLES.map(([gameplay, before, center, after, max, label]) => {
      const total =
        before + center + after + (gameplay === "chainLink" ? 20 : 0);
      const judgment = hsv.judge(config, {
        gameplay,
        before,
        center,
        after,
        total,
        max,
        cutNormal: [0.6, 0.6, 0.53],
        notePosition: [0, 1, 0.2],
        cutPoint: [0.05, 1.02, 0.2],
      });
      return {
        label,
        color: toHex(judgment.color),
        text: JSON.stringify(judgment.text),
      };
    });
  });
  const mode = $derived(displayMode(json));
  const raw = $derived(JSON.stringify(json, null, 2));

  let rawField = $state<HTMLTextAreaElement>();

  const commit = () => session.commit();
  const list = (key: string) =>
    Array.isArray(json[key]) ? (json[key] as HsvItem[]) : null;

  // the config with one list edited by the model
  function setList(key: string, next: HsvJson) {
    if (key in next) json[key] = next[key];
    else delete json[key];
    commit();
  }

  function setNumber(
    obj: Record<string, unknown>,
    key: string,
    text: string,
    int: boolean,
    def: number,
  ) {
    obj[key] = formNumber(text, int, def);
    commit();
  }

  function setText(obj: Record<string, unknown>, key: string, text: string) {
    obj[key] = text;
    commit();
  }

  function setVector(key: string, axis: number, text: string) {
    json[key] = vectorSet(json, key, axis, numberOrZero(text))[key];
    commit();
  }

  function toggleVector(key: string, on: boolean) {
    const next = vectorToggle(json, key, on);
    if (on) json[key] = next[key];
    else delete json[key];
    commit();
  }

  function toggleChainLink(on: boolean) {
    if (on) json.chainLinkDisplay = newChainLink();
    else delete json.chainLinkDisplay;
    commit();
  }

  function apply() {
    const text = rawField!.value;
    const loaded = hsv.loadConfig(text);
    if (!loaded.config && loaded.state === hsv.ConfigState.Broken)
      return session.say(`Not applied: ${loaded.error}`, true);
    let parsed: HsvJson;
    try {
      parsed = JSON.parse(text);
    } catch (e) {
      parsed = hsv.writeConfig(loaded.config!);
    }
    session.replace(parsed);
  }
</script>

{#snippet field(label: string, title: string, control: Snippet)}
  <div class="row" {title}>
    <span class="rowLabel">{label}</span>{@render control()}
  </div>
{/snippet}

{#snippet num(
  obj: Record<string, unknown>,
  key: string,
  int: boolean,
  def: number,
)}
  <input
    type="number"
    class="settingField"
    step={int ? "1" : "any"}
    disabled={readOnly}
    {@attach shownValue(obj[key] ?? def)}
    oninput={(e) => setNumber(obj, key, e.currentTarget.value, int, def)}
  />
{/snippet}

{#snippet check(obj: Record<string, unknown>, key: string, def: boolean)}
  <label class="switch">
    <input
      type="checkbox"
      checked={(obj[key] as boolean | undefined) ?? def}
      disabled={readOnly}
      onchange={(e) => {
        obj[key] = e.currentTarget.checked;
        commit();
      }}
    /><span class="slider"></span>
  </label>
{/snippet}

{#snippet text(obj: Record<string, unknown>, key: string)}
  <input
    type="text"
    class="hsvText"
    value={(obj[key] as string | undefined) ?? ""}
    spellcheck="false"
    disabled={readOnly}
    oninput={(e) => setText(obj, key, e.currentTarget.value)}
  />
{/snippet}

{#snippet color(obj: HsvItem)}
  {@const channels = Array.isArray(obj.color) ? obj.color : [1, 1, 1, 1]}
  <span class="hsvColor">
    <input
      type="color"
      value={toHex(channels)}
      disabled={readOnly}
      title="Red, green, blue"
      oninput={(e) => {
        obj.color = colorRgb(obj, e.currentTarget.value).color;
        commit();
      }}
    /><input
      type="number"
      class="settingField"
      step="0.05"
      min="0"
      disabled={readOnly}
      title={'The 4th value (HSV\'s "glow"; the fade replaces it)'}
      {@attach shownValue(channels[3] ?? 1)}
      oninput={(e) => {
        obj.color = colorAlpha(obj, e.currentTarget.value).color;
        commit();
      }}
    />
  </span>
{/snippet}

{#snippet vectorField(key: string)}
  {@const v = vector(json, key)}
  <span class="hsvVector">
    <input
      type="checkbox"
      checked={!!v}
      disabled={readOnly}
      onchange={(e) => toggleVector(key, e.currentTarget.checked)}
    />{#if v}{#each AXES as axis, i}<input
          type="number"
          class="settingField"
          step="0.05"
          disabled={readOnly}
          title={axis}
          {@attach shownValue(v[i])}
          oninput={(e) => setVector(key, i, e.currentTarget.value)}
        />{/each}{/if}
  </span>
{/snippet}

{#snippet row(spec: FormList, item: HsvItem)}
  {#if spec.kind === "judgment"}
    <span class="hsvCell">from {@render num(item, "threshold", true, 0)}</span>
    <span class="hsvCell hsvWide">{@render text(item, "text")}</span>
    {@render color(item)}
    <label class="hsvFade" title="Fade toward the next higher judgment's color">
      <input
        type="checkbox"
        checked={!!item.fade}
        disabled={readOnly}
        onchange={(e) => {
          item.fade = e.currentTarget.checked;
          commit();
        }}
      /> fade
    </label>
  {:else if spec.kind === "segment"}
    <span class="hsvCell">
      from {@render num(item, "threshold", !spec.fractional, 0)}
    </span>
    <span class="hsvCell hsvWide">{@render text(item, "text")}</span>
  {:else}
    <span class="hsvCell hsvWide">{@render text(item, "text")}</span>
    {@render color(item)}
    {#if spec.badCut}
      <select
        class="settingSelect"
        disabled={readOnly}
        onchange={(e) => {
          item.type = e.currentTarget.value;
          commit();
        }}
      >
        {#each hsv.BAD_CUT_TYPES as t}<option
            value={t}
            selected={(item.type || "All") === t}
          >
            {t === "All" ? "Any bad cut" : t}
          </option>{/each}
      </select>
    {/if}
  {/if}
{/snippet}

{#snippet listEdit(key: string)}
  {@const spec = lists[key]}
  {@const items = list(key)}
  <div class="hsvListEdit">
    <div class="hsvListHead">
      <span class="hsvListLabel">{spec.label}</span>{#if spec.nullable}<label
          class="hsvEnable"
          title="Leave out of the config"
        >
          <input
            type="checkbox"
            checked={!!items}
            disabled={readOnly}
            onchange={(e) =>
              setList(key, listEnable(json, key, e.currentTarget.checked))}
          /> in the config
        </label>{/if}
    </div>
    {#if items}
      {#each items as item, i}
        <div class="hsvRow">
          {@render row(spec, item)}
          {#if !readOnly}
            <button
              class="iconButton"
              title="Up"
              disabled={i === 0}
              onclick={() => setList(key, listUp(json, key, i))}
            >
              <Icon name="arrow-up" />
            </button>
            <button
              class="iconButton"
              title="Remove"
              onclick={() => setList(key, listRemove(json, key, i))}
            >
              <Icon name="trash-can" />
            </button>
          {/if}
        </div>
      {/each}
      {#if !readOnly}<button
          class="settingButton hsvAdd"
          onclick={() => setList(key, listAdd(json, key))}
        >
          <Icon name="plus" /> Add
        </button>{/if}
    {/if}
  </div>
{/snippet}

<div id="hsvStatus" class={["hsvStatus", !status.usable && "error"]}>
  <div>
    {status.config
      ? hsv.stateDescription(status.state, status.config)
      : `${hsv.stateDescription(status.state, null)} ${status.error || ""}`}
  </div>
  {#each status.warnings as warning}<div>{warning}</div>{/each}
  {#if session.sized}<div class={size > MAX_BYTES ? "error" : ""}>
      {(size / 1024).toFixed(1)} KB of 64 KB
    </div>{/if}
</div>
{#snippet version()}
  <span class="hsvVersion">
    {@render num(json, "majorVersion", true, 0)}.{@render num(
      json,
      "minorVersion",
      true,
      0,
    )}.{@render num(json, "patchVersion", true, 0)}
  </span>
{/snippet}
{@render field(
  "Version",
  "The HSV version the config is made for: older ones are migrated, newer ones refused",
  version,
)}
{#snippet modeSelect()}
  <select
    class="settingSelect"
    disabled={readOnly}
    onchange={(e) => {
      json.displayMode = e.currentTarget.value;
      commit();
    }}
  >
    {#each DISPLAY_MODES as m, i}<option value={m} selected={mode === i}>
        {m}
      </option>{/each}
  </select>
{/snippet}
{@render field(
  "Display mode",
  "Format: the judgment text with its tokens (%b %c %a %t %B %C %A %T %d %s %p %% %n); TextOnly: the text as is; Numeric: the score; ScoreOnTop / None: the score above / below the text; Directions: the text and the off-center arrow",
  modeSelect,
)}
{#snippet updates()}{@render check(
    json,
    "doIntermediateUpdates",
    true,
  )}{/snippet}
{@render field(
  "Intermediate updates",
  "Update the text while the after-cut swing is rated",
  updates,
)}
{#snippet maxSwing()}{@render check(
    json,
    "assumeMaxPostSwing",
    false,
  )}{/snippet}
{@render field(
  "Assume max post swing",
  "The first text counts the after-cut part as its maximum",
  maxSwing,
)}
{#snippet fixed()}{@render vectorField("fixedPosition")}{/snippet}
{@render field(
  "Fixed position",
  "The texts appear and stay here (x, y, z)",
  fixed,
)}
{#snippet offset()}{@render vectorField("targetPositionOffset")}{/snippet}
{@render field(
  "Target offset",
  "Added to where the texts fly (ignored with a fixed position)",
  offset,
)}
{#snippet decimals()}{@render num(
    json,
    "timeDependenceDecimalPrecision",
    true,
    1,
  )}{/snippet}
{@render field(
  "Time dependence decimals",
  "%t: digits after the point (0 to 99)",
  decimals,
)}
{#snippet power()}{@render num(
    json,
    "timeDependenceDecimalOffset",
    true,
    2,
  )}{/snippet}
{@render field(
  "Time dependence ×10^",
  "%t: the power of 10 it is multiplied by (0 to 38)",
  power,
)}
{@render listEdit("judgments")}
{@render listEdit("chainHeadJudgments")}
<div class="hsvListEdit">
  <div class="hsvListHead">
    <span class="hsvListLabel">Chain link display</span><label
      class="hsvEnable"
    >
      <input
        type="checkbox"
        checked={!!json.chainLinkDisplay}
        disabled={readOnly}
        onchange={(e) => toggleChainLink(e.currentTarget.checked)}
      /> in the config
    </label>
  </div>
  {#if json.chainLinkDisplay}
    {@const link = json.chainLinkDisplay}
    <div class="hsvRow">
      <span class="hsvCell hsvWide">
        {@render text(link, "text")}
      </span>{@render color(link)}
    </div>
  {/if}
</div>
{@render listEdit("beforeCutAngleJudgments")}
{@render listEdit("accuracyJudgments")}
{@render listEdit("afterCutAngleJudgments")}
{@render listEdit("timeDependenceJudgments")}
{#snippet randomBad()}{@render check(
    json,
    "randomizeBadCutDisplays",
    true,
  )}{/snippet}
{@render field(
  "Random bad cut texts",
  "Pick at random (else in turn)",
  randomBad,
)}
{@render listEdit("badCutDisplays")}
{#snippet randomMiss()}{@render check(
    json,
    "randomizeMissDisplays",
    true,
  )}{/snippet}
{@render field(
  "Random miss texts",
  "Pick at random (else in turn)",
  randomMiss,
)}
{@render listEdit("missDisplays")}
<h4>Preview</h4>
<div id="hsvPreview" class="hsvPreview">
  {#each samples as s}
    <div class="hsvSample">
      <span class="hsvSwatch" style={`background:${s.color}`}></span><span
        class="hsvSampleLabel"
      >
        {s.label}
      </span><code>{s.text}</code>
    </div>
  {/each}
</div>
<details class="hsvRawBox">
  <summary>JSON</summary>
  <textarea
    class="hsvRaw"
    rows="10"
    spellcheck="false"
    disabled={readOnly}
    value={raw}
    bind:this={rawField}></textarea>
</details>
{#if !readOnly}<button class="settingButton" onclick={apply}>
    Apply JSON
  </button>{/if}
