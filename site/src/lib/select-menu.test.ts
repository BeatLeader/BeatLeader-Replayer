// The page's dropdown list (./select-menu.svelte.ts, ./SelectMenu.svelte) in jsdom, built for the browser as the page's
// build compiles it: opening by a click and by the select's keys, moving past disabled options, type-ahead, picking
// (input + change) and closing; the closed select's arrows; the panels' keys kept from the page's shortcuts.
import assert from "node:assert/strict";
import fs from "node:fs";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { JSDOM } from "jsdom";
import { build } from "vite";

const site = fileURLToPath(new URL("../../", import.meta.url));
const cache = new URL(
  "../../node_modules/.cache/bsr-islands-test/select-menu/",
  import.meta.url,
);

let dom: JSDOM;

const select = () =>
  dom.window.document.getElementById("pick") as HTMLSelectElement;
const menu = () => dom.window.document.getElementById("selectMenu");
const options = () =>
  [...menu()!.querySelectorAll(".selectOption")] as HTMLElement[];
const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

async function buildModule(): Promise<{ setupControls(): void }> {
  const result = await build({
    configFile: false,
    root: site,
    logLevel: "error",
    mode: "production",
    plugins: [svelte()],
    resolve: { conditions: ["browser"] },
    build: {
      write: false,
      minify: false,
      modulePreload: false,
      target: "esnext",
      rolldownOptions: {
        input: { menu: "src/lib/select-menu.svelte.ts" },
        preserveEntrySignatures: "allow-extension",
        output: {
          entryFileNames: "[name].js",
          chunkFileNames: "chunks/[name]-[hash].js",
        },
      },
    },
  });
  for (const file of (Array.isArray(result)
    ? result
    : "output" in result
      ? [result]
      : []
  ).flatMap((o) => o.output)) {
    if (file.type !== "chunk") continue;
    const target = new URL(file.fileName, cache);
    fs.mkdirSync(new URL(".", target), { recursive: true });
    fs.writeFileSync(target, file.code);
  }
  return import(new URL("menu.js", cache).href);
}

before(async () => {
  dom = new JSDOM(
    '<!doctype html><html><head></head><body><div id="settingsContainer"><select id="pick" class="settingSelect" aria-label="Pick"><option value="a">Alpha</option><optgroup label="More"><option value="b" title="The second">Beta</option><option value="c" disabled>Gamma</option><option value="d">Delta</option></optgroup></select></div><select id="native"><option>x</option></select></body></html>',
    { url: "https://replays.example/", pretendToBeVisual: true },
  );
  const window = dom.window;
  for (const name of [
    "Node",
    "Element",
    "HTMLElement",
    "Text",
    "Comment",
    "Event",
    "MouseEvent",
    "KeyboardEvent",
    "MutationObserver",
  ]) {
    Object.defineProperty(globalThis, name, {
      value: window[name as keyof typeof window],
      configurable: true,
      writable: true,
    });
  }
  const globals = {
    window,
    document: window.document,
    navigator: window.navigator,
    innerWidth: 1280,
    innerHeight: 720,
    requestAnimationFrame: window.requestAnimationFrame.bind(window),
    cancelAnimationFrame: window.cancelAnimationFrame.bind(window),
  };
  for (const [name, value] of Object.entries(globals))
    Object.defineProperty(globalThis, name, {
      value,
      configurable: true,
      writable: true,
    });
  // jsdom lays nothing out: the select counts as shown
  select().getClientRects = () => [{}] as unknown as DOMRectList;
  (await buildModule()).setupControls();
});

after(() => dom?.window.close());

function fire(
  el: EventTarget,
  type: string,
  init: Record<string, unknown> = {},
) {
  const Kind = type.startsWith("key")
    ? dom.window.KeyboardEvent
    : dom.window.MouseEvent;
  const event = new Kind(type, { bubbles: true, cancelable: true, ...init });
  el.dispatchEvent(event);
  return event;
}

test("a click opens the list in the panel holding the select: its groups and options", () => {
  const event = fire(select(), "mousedown", { button: 0 });
  assert.ok(event.defaultPrevented);
  const list = menu()!;
  assert.equal(
    list.parentElement,
    dom.window.document.getElementById("settingsContainer"),
  );
  assert.deepEqual(
    [
      list.className,
      list.getAttribute("role"),
      list.getAttribute("aria-label"),
      list.style.position,
    ],
    ["selectMenu", "listbox", "Pick", "absolute"],
  );
  assert.deepEqual(
    [...list.children].map((el) => [el.className, el.textContent]),
    [
      ["selectOption selected active", "Alpha"],
      ["selectGroup", "More"],
      ["selectOption inGroup", "Beta"],
      ["selectOption inGroup disabled", "Gamma"],
      ["selectOption inGroup", "Delta"],
    ],
  );
  assert.deepEqual(
    options().map((el) => [
      el.id,
      el.getAttribute("aria-selected"),
      el.getAttribute("aria-disabled"),
      el.title,
    ]),
    [
      ["selectMenuOption0", "true", null, ""],
      ["selectMenuOption1", "false", null, "The second"],
      ["selectMenuOption2", "false", "true", ""],
      ["selectMenuOption3", "false", null, ""],
    ],
  );
  assert.deepEqual(
    [
      select().getAttribute("aria-expanded"),
      select().getAttribute("aria-controls"),
      select().getAttribute("aria-activedescendant"),
    ],
    ["true", "selectMenu", "selectMenuOption0"],
  );
  assert.equal(dom.window.document.activeElement, select());
});

test("the keys move past disabled options and Enter picks: input and change, the list closed", async () => {
  const events: string[] = [];
  for (const type of ["input", "change"])
    select().addEventListener(type, () => events.push(type));
  fire(select(), "keydown", { key: "ArrowDown" });
  assert.equal(
    select().getAttribute("aria-activedescendant"),
    "selectMenuOption1",
  );
  fire(select(), "keydown", { key: "ArrowDown" });
  assert.equal(
    select().getAttribute("aria-activedescendant"),
    "selectMenuOption3",
  );
  await settle();
  assert.deepEqual(
    options().map((el) => el.classList.contains("active")),
    [false, false, false, true],
  );
  const enter = fire(select(), "keydown", { key: "Enter" });
  assert.ok(enter.defaultPrevented);
  assert.equal(select().value, "d");
  assert.deepEqual(events, ["input", "change"]);
  assert.equal(menu(), null);
  assert.deepEqual(
    [
      select().getAttribute("aria-expanded"),
      select().hasAttribute("aria-activedescendant"),
    ],
    ["false", false],
  );
});

test("type-ahead, a click on an option, Escape and a second click close it", () => {
  fire(select(), "keydown", { key: " " });
  assert.ok(menu());
  assert.equal(
    select().getAttribute("aria-activedescendant"),
    "selectMenuOption3",
  );
  fire(select(), "keydown", { key: "b" });
  assert.equal(
    select().getAttribute("aria-activedescendant"),
    "selectMenuOption1",
  );
  fire(options()[0], "click");
  assert.deepEqual([select().value, menu()], ["a", null]);
  fire(select(), "mousedown", { button: 0 });
  fire(select(), "keydown", { key: "Escape" });
  assert.equal(menu(), null);
  fire(select(), "mousedown", { button: 0 });
  fire(select(), "mousedown", { button: 0 });
  assert.equal(menu(), null);
});

test("options arriving while open show; a click outside closes", async () => {
  fire(select(), "mousedown", { button: 0 });
  const option = dom.window.document.createElement("option");
  option.value = "e";
  option.textContent = "Epsilon";
  select().append(option);
  await settle();
  assert.deepEqual(
    options().map((el) => el.textContent),
    ["Alpha", "Beta", "Gamma", "Delta", "Epsilon"],
  );
  fire(dom.window.document.body, "pointerdown");
  assert.equal(menu(), null);
  option.remove();
});

test("closed: an arrow steps one option, not past the ends; other selects stay native", () => {
  select().value = "a";
  fire(select(), "keydown", { key: "ArrowUp" });
  assert.equal(select().value, "a");
  fire(select(), "keydown", { key: "ArrowDown" });
  assert.equal(select().value, "b");
  const native = dom.window.document.getElementById("native")!;
  assert.equal(
    fire(native, "mousedown", { button: 0 }).defaultPrevented,
    false,
  );
  assert.equal(menu(), null);
});

test("the panels keep their keys from the page’s shortcuts", () => {
  const heard: string[] = [];
  dom.window.document.addEventListener("keydown", (e) => heard.push(e.key));
  fire(select(), "keydown", { key: "k" });
  fire(select(), "keydown", { key: "F5" });
  fire(dom.window.document.body, "keydown", { key: "k" });
  assert.deepEqual(heard, ["F5", "k"]);
});

test("inside [data-pick-returns-focus] a click pick gives the focus up, a key pick keeps it", () => {
  const document = dom.window.document;
  const host = document.createElement("div");
  host.dataset.pickReturnsFocus = "";
  host.innerHTML =
    '<select id="edit" class="settingSelect"><option value="a">A</option><option value="b">B</option></select>';
  document.body.append(host);
  const edit = document.getElementById("edit") as HTMLSelectElement;
  edit.getClientRects = () => [{}] as unknown as DOMRectList;
  fire(edit, "mousedown", { button: 0 });
  assert.equal(document.activeElement, edit);
  fire(options()[1], "click");
  assert.deepEqual([edit.value, menu()], ["b", null]);
  assert.notEqual(document.activeElement, edit);
  fire(edit, "mousedown", { button: 0 });
  fire(edit, "keydown", { key: "ArrowUp" });
  fire(edit, "keydown", { key: "Enter" });
  assert.deepEqual([edit.value, menu()], ["a", null]);
  assert.equal(document.activeElement, edit);
  host.remove();
});
