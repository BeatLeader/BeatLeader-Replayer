<script lang="ts">
  import { tick } from "svelte";
  import {
    CONTEXT_TOKENS,
    applyStyle,
    insertItem,
    labels,
    parse,
    partner,
    removeItem,
    serialize,
    sizeAt,
    tagInfo,
    token,
    wrappedBy,
    type StyleName,
    type StyleValue,
    type TextItem,
    type TokenContext,
  } from "../../../app/hud/hsv-edit.ts";
  import type { PreviewAssets } from "./render2d.ts";
  import PreviewCanvas from "./PreviewCanvas.svelte";
  import type { EditSession } from "./session.svelte.ts";
  import TextField from "./TextField.svelte";

  interface Props {
    session: EditSession;
    selection: string;
    text: string;
    ctx: TokenContext;
    onchange: (text: string) => void;
    caption: string;
    preview: (
      canvas: HTMLCanvasElement,
      text: string,
      assets: PreviewAssets,
    ) => void;
  }

  // A text as chips of plain-named parts: click (shift-click) selects, drag or Alt + ← / → moves, Delete removes.
  // `selection`: the key its selection is kept under; `preview` draws the text as the scene does.
  let { session, selection, text, ctx, onchange, caption, preview }: Props =
    $props();

  type Range = [number, number];

  const SIZES = [50, 70, 80, 100, 120, 150, 200, 250, 300];
  const STYLES: [StyleName, string, string][] = [
    ["b", "B", "Bold"],
    ["i", "I", "Italic"],
    ["u", "U", "Underline"],
    ["s", "S", "Strikethrough"],
  ];
  const readOnly = $derived(session.readOnly);

  const allowed = $derived(CONTEXT_TOKENS[ctx]);
  const items = $derived(parse(text, ctx));
  const names = $derived(labels(items));
  // the selection survives only for the text it was made in (another control may have changed it)
  const sel = $derived.by((): Range | null => {
    const kept = session.view.sel[selection];
    return kept && kept.text === text && kept.range[1] < items.length
      ? [kept.range[0], kept.range[1]]
      : null;
  });
  const range = (): Range => sel || [0, items.length - 1];

  // the selection's text field: one per selection made (typing keeps it), gone once another control changes the text
  let field = $state<{
    id: number;
    range: Range;
    plain: boolean;
    value: string;
    focus: boolean;
    text: string;
  } | null>(null);
  let fields = 0;
  const shownField = $derived(field && field.text === text ? field : null);

  let chips = $state<HTMLDivElement>();
  let sizeSelect = $state<HTMLSelectElement>();
  let dragging = $state(false);
  let mark = $state<{ left: number; top: number; height: number } | null>(null);
  let drag: {
    range: Range;
    x: number;
    y: number;
    active: boolean;
    id: number;
    target: HTMLElement;
    gap?: number;
  } | null = null;

  function remember(next: Range | null, written: string) {
    session.view.sel[selection] = next
      ? { range: [next[0], next[1]], text: written }
      : null;
  }

  // The parts written; the selection follows them.
  function write(next: TextItem[], nextSel: Range | null): string {
    const written = serialize(next, ctx);
    remember(nextSel, written);
    onchange(written);
    return written;
  }

  // a plain text part as it reads, anything else as HSV's format text
  function openField(
    list: TextItem[],
    at: Range | null,
    written: string,
    focus = false,
  ) {
    if (!at || readOnly) {
      field = null;
      return;
    }
    const one = at[0] === at[1] ? list[at[0]] : null;
    const plain = !!one && one.k === "text";
    field = {
      id: ++fields,
      range: [at[0], at[1]],
      plain,
      value: plain ? one!.v : serialize(list.slice(at[0], at[1] + 1), ctx),
      focus,
      text: written,
    };
  }

  function change(next: TextItem[], nextSel: Range | null, focus = false) {
    openField(next, nextSel, write(next, nextSel), focus);
  }

  // What the typed text parses into replaces the field's parts.
  function typed(value: string) {
    const f = field!;
    const parts: TextItem[] = f.plain
      ? value
        ? [{ k: "text", v: value }]
        : []
      : parse(value, ctx);
    const next = [
      ...items.slice(0, f.range[0]),
      ...parts,
      ...items.slice(f.range[1] + 1),
    ];
    f.range = [f.range[0], f.range[0] + parts.length - 1];
    f.text = serialize(next, ctx);
    write(next, parts.length ? [f.range[0], f.range[1]] : null);
  }

  function select(e: MouseEvent, i: number) {
    const next: Range | null =
      e.shiftKey && sel
        ? [Math.min(sel[0], i), Math.max(sel[1], i)]
        : sel && sel[0] === i && sel[1] === i
          ? null
          : [i, i];
    remember(next, text);
    openField(items, next, text);
  }

  // a tag takes its partner with it
  function removeSelected() {
    if (!sel) return;
    let list = items;
    // each part's index in `items`
    let origins = items.map((_, i) => i);
    for (let o = sel[0]; o <= sel[1]; o++) {
      const k = origins.indexOf(o);
      if (k < 0) continue;
      const other = list[k].k === "tag" ? partner(list, k) : -1;
      list = removeItem(list, k);
      origins = origins.filter((_, j) => j !== k && j !== other);
    }
    change(list, null);
  }

  // Moves the parts [s0, s1] before item `gap`; the selection follows them (its new range, null when it stays).
  function moveTo(s0: number, s1: number, gap: number): Range | null {
    if (gap < 0 || gap > items.length || (gap >= s0 && gap <= s1 + 1))
      return null;
    const block = items.slice(s0, s1 + 1);
    const rest = [...items.slice(0, s0), ...items.slice(s1 + 1)];
    const at = gap > s1 ? gap - block.length : gap;
    const moved: Range = [at, at + block.length - 1];
    change([...rest.slice(0, at), ...block, ...rest.slice(at)], moved);
    return moved;
  }

  function insert(item: TextItem) {
    const at = sel ? sel[1] + 1 : items.length;
    change(
      insertItem(items, at, item),
      [at, at],
      item.k === "text" && item.v !== "\n",
    );
  }

  // on the selected parts, else on the whole text
  function style(name: StyleName, value: StyleValue) {
    if (!items.length) return;
    const s = range();
    const next = applyStyle(items, s[0], s[1], name, value);
    const shift = Math.sign(next.length - items.length);
    change(next, [s[0] + shift, s[1] + shift]);
  }

  const toggle = (name: StyleName) =>
    style(name, wrappedBy(items, range()[0], range()[1], name) ? null : true);

  // a selected size tag (its opening one)
  function sizeTagAt(): number {
    if (!sel || sel[0] !== sel[1]) return -1;
    const one = items[sel[0]];
    if (one.k !== "tag") return -1;
    const t = tagInfo(one.v);
    if (t.name !== "size") return -1;
    return t.close ? partner(items, sel[0]) : sel[0];
  }

  // The size select shows a selected size tag's value, else the size in effect at the selection's start.
  const size = $derived.by((): { value: string; custom: string | null } => {
    const tag = sizeTagAt();
    const value =
      tag >= 0
        ? tagInfo(items[tag].v).value
        : items.length
          ? sizeAt(items, range()[0])
          : null;
    const m = value ? /^(\d+(?:\.\d+)?)%$/.exec(value) : null;
    if (!value) return { value: "", custom: null };
    if (m && SIZES.includes(Number(m[1])))
      return { value: String(Number(m[1])), custom: null };
    return { value: "custom", custom: value };
  });

  // Re-sizes a selected size tag in place, else wraps / re-values the selection.
  async function pickSize(value: string) {
    if (!value || value === "custom") return;
    const tag = sizeTagAt();
    if (tag >= 0 && value !== "none") {
      const next = items.slice();
      next[tag] = { k: "tag", v: `<size=${value}%>` };
      change(next, sel);
    } else style("size", value === "none" ? null : Number(value));
    await tick();
    if (sizeSelect) sizeSelect.value = size.value;
  }

  function chipButtons(): HTMLElement[] {
    return chips ? [...chips.querySelectorAll<HTMLElement>(".hsvChip")] : [];
  }

  function key(e: KeyboardEvent) {
    if (readOnly) return;
    if ((e.key === "Delete" || e.key === "Backspace") && e.target === chips) {
      e.preventDefault();
      removeSelected();
    } else if (
      e.altKey &&
      (e.key === "ArrowLeft" || e.key === "ArrowRight") &&
      sel
    ) {
      e.preventDefault();
      e.stopPropagation();
      const [s0, s1] = sel;
      const moved = moveTo(s0, s1, e.key === "ArrowLeft" ? s0 - 1 : s1 + 2);
      if (moved) tick().then(() => chipButtons()[moved[0]]?.focus());
    }
  }

  // drag and drop of a chip (or the selection it is in) to a gap between chips; a press without a move stays a click
  function gapAt(x: number, y: number): number {
    const buttons = chipButtons();
    for (let k = 0; k < buttons.length; k++) {
      const r = buttons[k].getBoundingClientRect();
      if (y < r.top - 3) return k;
      if (y <= r.bottom + 3 && x < r.left + r.width / 2) return k;
    }
    return buttons.length;
  }

  function showMark(gap: number) {
    const buttons = chipButtons();
    const ref = buttons[Math.min(gap, buttons.length - 1)];
    if (!ref || !chips) return;
    const box = chips.getBoundingClientRect();
    const r = ref.getBoundingClientRect();
    const x = gap < buttons.length ? r.left - 2 : r.right + 1;
    mark = { left: x - box.left, top: r.top - box.top, height: r.height };
  }

  function startDrag(e: PointerEvent, i: number) {
    if (readOnly || e.button > 0) return;
    const inSel = sel && i >= sel[0] && i <= sel[1];
    drag = {
      range: inSel ? [sel![0], sel![1]] : [i, i],
      x: e.clientX,
      y: e.clientY,
      active: false,
      id: e.pointerId,
      target: e.currentTarget as HTMLElement,
    };
  }

  function dragMove(e: PointerEvent) {
    if (!drag || e.pointerId !== drag.id) return;
    if (!drag.active) {
      if (Math.hypot(e.clientX - drag.x, e.clientY - drag.y) < 6) return;
      drag.active = true;
      dragging = true;
      try {
        drag.target.setPointerCapture(e.pointerId);
      } catch (err) {}
    }
    drag.gap = gapAt(e.clientX, e.clientY);
    showMark(drag.gap);
  }

  const swallowClick = (e: Event) => {
    e.stopPropagation();
    e.preventDefault();
  };

  function endDrag(e: PointerEvent, drop: boolean) {
    if (!drag || e.pointerId !== drag.id) return;
    const d = drag;
    drag = null;
    dragging = false;
    mark = null;
    if (!d.active || !chips) return;
    // the click that follows the release belongs to the drag, not to a selection
    const box = chips;
    box.addEventListener("click", swallowClick, { capture: true, once: true });
    setTimeout(
      () => box.removeEventListener("click", swallowClick, { capture: true }),
      50,
    );
    if (drop && d.gap !== undefined) moveTo(d.range[0], d.range[1], d.gap);
  }

  function chipTitle(it: TextItem, known: boolean): string {
    const what =
      it.k === "tok"
        ? known
          ? token(it.v)?.hint || ""
          : "Not filled in here: shows as written"
        : it.k === "tag"
          ? `Style tag ${it.v}`
          : "Text";
    return what + (readOnly ? "" : " (drag to move it, or Alt + ← / →)");
  }
</script>

<div class="hsvBuilder">
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_static_element_interactions -->
  <div
    class={["hsvChips", dragging && "dragging"]}
    tabindex="0"
    aria-label="The text’s parts: click to select, shift-click for more, Delete removes"
    bind:this={chips}
    onkeydown={key}
    onpointermove={dragMove}
    onpointerup={(e) => endDrag(e, true)}
    onpointercancel={(e) => endDrag(e, false)}
  >
    {#each items as it, i}
      {@const known = it.k !== "tok" || allowed.includes(it.v)}
      <button
        class={[
          "hsvChip",
          it.k,
          !known && "unknown",
          sel && i >= sel[0] && i <= sel[1] && "selected",
          it.k === "tag" && tagInfo(it.v).close && "close",
        ]}
        title={chipTitle(it, known)}
        onpointerdown={(e) => startDrag(e, i)}
        onclick={(e) => select(e, i)}
      >
        {known || it.k !== "tok" ? names[i] || "␣" : `%${it.v}`}
      </button>
    {/each}
    {#if !items.length}<span class="hsvFaint">
        {readOnly ? "Empty" : "Empty: add parts below."}
      </span>{/if}
    {#if mark}<div
        class="hsvDropMark"
        style={`left:${mark.left}px;top:${mark.top}px;height:${mark.height}px`}
      ></div>{/if}
  </div>
  <div class="hsvRow">
    {#if shownField}
      {#key shownField.id}
        <TextField
          plain={shownField.plain}
          value={shownField.value}
          focus={shownField.focus}
          oninput={typed}
          onremove={removeSelected}
        />
      {/key}
    {/if}
  </div>
  {#if !readOnly}
    <div class="hsvTools">
      <span class="hsvCell">Add</span><button
        class="hsvAddChip"
        onclick={() => insert({ k: "text", v: "text" })}
      >
        text
      </button>{#each allowed as letter}{#if letter !== "%"}
          {@const t = token(letter)}
          <button
            class="hsvAddChip tok"
            title={t?.hint}
            onclick={() => insert({ k: "tok", v: letter })}
          >
            {t?.label}
          </button>
        {/if}{/each}{#if !allowed.includes("n")}<button
          class="hsvAddChip"
          title="Starts a new line"
          onclick={() => insert({ k: "text", v: "\n" })}
        >
          line break
        </button>{/if}
    </div>
    <div class="hsvTools">
      <span class="hsvCell">Style</span><select
        class="settingSelect"
        title="Size of the selected parts (or of the whole text): shows the size they have"
        value={size.value}
        bind:this={sizeSelect}
        onchange={(e) => pickSize(e.currentTarget.value)}
      >
        <option value="" disabled>size</option>
        <option value="custom" disabled hidden={size.custom === null}>
          {size.custom ?? ""}
        </option>
        {#each SIZES as v}<option value={String(v)}>{v}%</option>{/each}
        <option value="none">no size</option>
      </select>{#each STYLES as [name, label, title]}<button
          class={`hsvStyle hsvStyle-${name}`}
          {title}
          onclick={() => toggle(name)}
        >
          {label}
        </button>{/each}<input
        type="color"
        value="#ffffff"
        title="Color of the selected parts (or of the whole text)"
        aria-label="Part color"
        oninput={(e) => style("color", e.currentTarget.value)}
      /><button
        class="hsvStyle"
        title="Remove the color of the selected parts"
        onclick={() => style("color", null)}
      >
        no color
      </button>
    </div>
  {/if}
  <PreviewCanvas
    width={320}
    height={76}
    class="hsvTextPreview"
    draw={(canvas, a) => preview(canvas, text, a)}
  />
  <div class="hsvFaint">{caption}</div>
</div>
