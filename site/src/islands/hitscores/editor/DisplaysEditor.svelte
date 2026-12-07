<script lang="ts">
  import * as hsv from "../../../app/hud/hsv-config.ts";
  import { fromHex, toHex, type HsvItem } from "../../../app/hud/hsv-edit.ts";
  import { drawText, type PreviewAssets } from "./render2d.ts";
  import OpacityControl from "./OpacityControl.svelte";
  import {
    BG,
    DPR,
    HSV_TEXT,
    fourth,
    opaque,
    type EditSession,
  } from "./session.svelte.ts";
  import TextBuilder from "./TextBuilder.svelte";

  interface Props {
    session: EditSession;
  }

  // The texts that show instead of the game's MISS and X.
  let { session }: Props = $props();

  const BAD_TYPES = [
    ["All", "Any bad cut"],
    ["WrongDirection", "Wrong direction"],
    ["WrongColor", "Wrong saber"],
    ["Bomb", "Bomb hit"],
  ];
  const PARTS: {
    key: string;
    title: string;
    randomKey: string;
    bad: boolean;
  }[] = [
    {
      key: "missDisplays",
      title: "Misses",
      randomKey: "randomizeMissDisplays",
      bad: false,
    },
    {
      key: "badCutDisplays",
      title: "Bad cuts and bomb hits",
      randomKey: "randomizeBadCutDisplays",
      bad: true,
    },
  ];

  const listOf = (key: string) =>
    Array.isArray(session.json[key]) ? (session.json[key] as HsvItem[]) : null;

  function counted(bad: boolean): number | null {
    const stats = session.stats;
    return stats.state === "ready"
      ? bad
        ? stats.bad + stats.bombs
        : stats.misses
      : null;
  }

  function add(key: string, bad: boolean) {
    const item: HsvItem = bad
      ? { text: "Bad cut", color: [1, 0.3, 0.3, 1], type: "All" }
      : { text: "MISS", color: [1, 0.3, 0.3, 1] };
    session.json[key] = [...(listOf(key) || []), item];
    session.commit();
  }

  function remove(key: string, i: number) {
    listOf(key)!.splice(i, 1);
    session.commit();
  }

  const preview =
    (item: HsvItem) =>
    (canvas: HTMLCanvasElement, text: string, a: PreviewAssets) =>
      drawText(canvas, a, text, opaque(hsv.readColor(item.color)), HSV_TEXT, {
        maxScale: 140 * DPR,
        pad: 6 * DPR,
        background: BG,
      });
</script>

<div>
  {#each PARTS as part}
    {@const list = listOf(part.key)}
    {@const count = counted(part.bad)}
    {@const mark = part.bad ? "X" : "MISS"}
    <div class="hsvSection">
      <h4>{part.title}</h4>
      <p class="hint">
        {(list && list.length
          ? `Your texts instead of the game’s ${mark}.`
          : `None: the game’s ${mark} shows.`) +
          (count !== null ? ` This replay has ${count}.` : "")}
      </p>
      {#if list && list.length > 1}
        <div class="hsvRow">
          <span class="hsvCell">Which text shows</span><select
            class="settingSelect"
            disabled={session.readOnly}
            onchange={(e) => {
              session.json[part.randomKey] = e.currentTarget.value === "random";
              session.commit();
            }}
          >
            <option
              value="random"
              selected={session.json[part.randomKey] !== false}
            >
              one at random
            </option>
            <option
              value="turn"
              selected={session.json[part.randomKey] === false}
            >
              each in turn
            </option>
          </select>
        </div>
      {/if}
      {#each list || [] as item, i}
        <div class="hsvDisplay">
          <div class="hsvRow">
            <span class="hsvCell">Color</span><input
              type="color"
              value={toHex(hsv.readColor(item.color))}
              disabled={session.readOnly}
              aria-label="Color"
              oninput={(e) => {
                item.color = [...fromHex(e.currentTarget.value), fourth(item)];
                session.commit();
              }}
            /><OpacityControl {session} {item} />{#if part.bad}<select
                class="settingSelect"
                disabled={session.readOnly}
                title="Which bad cuts it is for"
                onchange={(e) => {
                  item.type = e.currentTarget.value;
                  session.commit();
                }}
              >
                {#each BAD_TYPES as [value, label]}<option
                    {value}
                    selected={(item.type || "All") === value}
                  >
                    {label}
                  </option>{/each}
              </select>{/if}{#if !session.readOnly}<button
                class="settingButton"
                onclick={() => remove(part.key, i)}
              >
                Remove
              </button>{/if}
          </div>
          <TextBuilder
            {session}
            selection={`${part.key}:${i}`}
            text={item.text ?? ""}
            ctx="plain"
            onchange={(text) => {
              item.text = text;
              session.commit();
            }}
            caption="Its text"
            preview={preview(item)}
          />
        </div>
      {/each}
      {#if !session.readOnly}<button
          class="settingButton"
          onclick={() => add(part.key, part.bad)}
        >
          {part.bad ? "Add a bad cut text" : "Add a miss text"}
        </button>{/if}
    </div>
  {/each}
</div>
