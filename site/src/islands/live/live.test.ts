// The live view in jsdom: src/app/live/live.ts and its UI (this folder) as the page's client build makes them
// (vite.client.ts), over the live package (src/app/pkg-live), a stand-in for the page and a scripted WebSocket.
import "#lib/node-boot.ts";
import assert from "node:assert/strict";
import fs from "node:fs";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";
import { buildClient, type ClientBuild } from "../../../vite.client.ts";

const site = fileURLToPath(new URL("../../../", import.meta.url));
const app = new URL("../../app/", import.meta.url);
const cache = new URL(
  "../../../node_modules/.cache/bsr-islands-test/live/",
  import.meta.url,
);
// the page's bar and timeline the view adds to
const PAGE =
  '<div id="barMid"><p id="songTime"></p><div id="infoChips"></div></div><div id="barRight"><button id="settingsButton"></button></div><div id="timelineTrack"></div>';

type Message = Record<string, unknown> & {
  action?: string;
  requestId?: string;
};

class FakeSocket {
  static all: FakeSocket[] = [];
  url: string;
  sent: Message[] = [];
  binaryType = "";
  onopen: (() => void) | null = null;
  onmessage: ((e: { data: string }) => void) | null = null;
  onclose: ((e: { code: number; reason: string }) => void) | null = null;
  onerror: (() => void) | null = null;
  constructor(url: string) {
    this.url = url;
    FakeSocket.all.push(this);
  }
  send(text: string) {
    this.sent.push(JSON.parse(text));
  }
  close() {}
  last(action: string): Message | undefined {
    return [...this.sent].reverse().find((m) => m.action === action);
  }
  event(msg: Record<string, unknown>) {
    this.onmessage!({ data: JSON.stringify(msg) });
  }
  reply(action: string, msg: Record<string, unknown>) {
    const asked = this.last(action);
    assert.ok(asked, `no ${action} sent`);
    this.event({ ...msg, requestId: asked.requestId });
  }
}

interface LiveLike {
  start(playerId: string): void;
  stop(): void;
  info(): { card: string | null; connection: string };
}

// loader.ts's yield channel, which would keep node running
const channels: MessageChannel[] = [];

let client: ClientBuild;
let dom: JSDOM;
let LiveView: new (page: object) => LiveLike;
let live: LiveLike;
let ws: FakeSocket;

const $ = (selector: string) =>
  dom.window.document.querySelector(selector) as HTMLElement | null;
const $$ = (selector: string) =>
  [...dom.window.document.querySelectorAll(selector)] as HTMLElement[];
const text = (selector: string) => ($(selector)?.textContent ?? "").trim();
const settle = async (n = 3) => {
  for (let i = 0; i < n; i++)
    await new Promise((resolve) => setTimeout(resolve, 0));
};
const key = (target: EventTarget, init: KeyboardEventInit) =>
  target.dispatchEvent(
    new dom.window.KeyboardEvent("keydown", {
      bubbles: true,
      cancelable: true,
      ...init,
    }),
  );
const type = (input: HTMLInputElement, value: string) => {
  input.value = value;
  input.setSelectionRange(value.length, value.length);
  input.dispatchEvent(new dom.window.Event("input", { bubbles: true }));
};

// the page as the live view uses it, without a load (an offline channel loads nothing)
const page = {
  params: new URLSearchParams(""),
  song: { playing: false, pause() {}, resume() {} },
  player: () => ({ live_apply: () => false }),
  load: () => null,
  pending: () => null,
  dropPending() {},
  newLoad() {
    throw new Error("no load expected");
  },
  seek() {},
  currentTime: () => 0,
  duration: () => 0,
  hitSoundsRefresh() {},
  loadedEnv: () => null,
  envOfInfo: () => null,
  packOf: () => "base",
};

const COMMANDS = [
  {
    name: "!bsr",
    aliases: ["!sr"],
    kind: "builtin",
    minRole: "viewer",
    usage: "!bsr <key>",
  },
  {
    name: "!discord",
    aliases: ["!dc"],
    kind: "text",
    minRole: "viewer",
    description: "The Discord link",
  },
];
const message = (
  id: number,
  user: { id: string; name: string; role?: string },
  text: string,
) => ({
  id: `m${id}`,
  seq: id,
  ts: id * 1000,
  songTime: null,
  recordingId: null,
  user: { role: "viewer", badges: [], ...user },
  text,
  replyTo: null,
});

before(async () => {
  process.env.NODE_ENV = "production";
  client = await buildClient(site, "error");
  dom = new JSDOM(
    `<!doctype html><html><head></head><body id="body">${PAGE}</body></html>`,
    { url: "https://replays.example/?live=1001", pretendToBeVisual: true },
  );
  const window = dom.window;
  // the page's audio unlock on a click (song.ts)
  window.HTMLMediaElement.prototype.play = async () => {};
  window.HTMLMediaElement.prototype.pause = () => {};
  const wasm = fs.readFileSync(new URL("pkg-live/bsr_live_web_bg.wasm", app));
  const globals = {
    window,
    document: window.document,
    customElements: window.customElements,
    localStorage: window.localStorage,
    location: window.location,
    history: window.history,
    navigator: window.navigator,
    WebSocket: FakeSocket,
    MessageChannel: class extends MessageChannel {
      constructor() {
        super();
        channels.push(this);
      }
    },
    // the package's wasm from its file; the channel's profile
    fetch: async (url: string | URL) => {
      const href = String(url);
      if (/bsr_live_web_bg[^/]*\.wasm$/.test(href))
        return new Response(wasm, {
          headers: { "Content-Type": "application/wasm" },
        });
      if (href.includes("/player/1001"))
        return new Response(
          JSON.stringify({
            id: "1001",
            name: "MockStreamer",
            avatar: "https://a/p.png",
          }),
        );
      return new Response("", { status: 404 });
    },
  };
  for (const name of [
    "Node",
    "Element",
    "HTMLElement",
    "HTMLInputElement",
    "HTMLMediaElement",
    "Text",
    "Comment",
    "Event",
    "KeyboardEvent",
    "MouseEvent",
    "MutationObserver",
  ]) {
    Object.defineProperty(globalThis, name, {
      value: window[name as keyof typeof window],
      configurable: true,
      writable: true,
    });
  }
  for (const [name, value] of Object.entries(globals))
    Object.defineProperty(globalThis, name, {
      value,
      configurable: true,
      writable: true,
    });
  // Svelte's runtime reads the DOM's prototypes as it loads
  for (const chunk of client.chunks) {
    const target = new URL(chunk.fileName, cache);
    fs.mkdirSync(new URL(".", target), { recursive: true });
    fs.writeFileSync(target, chunk.code);
  }
  ({ LiveView } = await import(
    new URL(
      client.chunks.find((chunk) => chunk.facade === "src/app/live/live.ts")!
        .fileName,
      cache,
    ).href
  ));
});

after(() => {
  live?.stop();
  dom?.window.close();
  for (const channel of channels) channel.port1.close();
});

test("the live view, its UI and the package are chunks of their own", () => {
  const view = client.chunks.find(
    (chunk) => chunk.facade === "src/app/live/live.ts",
  )!;
  assert.deepEqual(view.modules.sort(), [
    "src/app/live/live-events.ts",
    "src/app/live/live-phases.ts",
    "src/app/live/live.ts",
    "src/app/live/up-next.ts",
  ]);
  const ui = client.chunks.find(
    (chunk) => chunk.facade === "src/islands/live/mount.ts",
  )!;
  assert.ok(ui.modules.includes("src/islands/live/chat/ChatPanelView.svelte"));
  assert.deepEqual(
    ui.modules.filter((id) => !id.startsWith("src/islands/live/")),
    [],
  );
  const shell = client.chunks.find((chunk) =>
    chunk.modules.includes("src/app/live/shell/index.ts"),
  )!;
  assert.ok(
    view.imports.includes(shell.fileName) &&
      ui.imports.includes(shell.fileName),
  );
  assert.ok(
    view.code.includes(ui.fileName.split("/").pop()!),
    "the view imports its UI",
  );
});

test("a live view mounts its pill after the time, its card, the chat, its button and marks", async () => {
  live = new LiveView(page);
  live.start("1001");
  ws = FakeSocket.all[0];
  const pill = $("#liveButton")!;
  assert.equal(pill.previousElementSibling, $("#songTime"));
  assert.equal(text(".liveText"), "LIVE");
  assert.equal(pill.dataset.state, "wait");
  assert.equal(text(".liveCardTitle"), "Joining 1001's stream...");
  assert.ok(!$("#liveCard")!.hidden);
  assert.ok(dom.window.document.documentElement.classList.contains("live"));
  assert.ok(
    dom.window.document.documentElement.classList.contains("liveChatOpen"),
  );
  assert.equal($("#barRight")!.firstElementChild, $(".lcButton"));
  assert.ok($("#timelineTrack .lcMarks"));
  assert.equal(text(".lcEmpty"), "No messages yet. Say hi!");
  assert.ok(
    $(".lcInputRow")!.hidden && !$(".lcLogin")!.hidden,
    "a guest gets the login line",
  );
  await settle();
  assert.equal(ws.url, "wss://sockets.api.beatleader.com/stream/player/listen");
});

test("joined: the offline card, the history, the info and the queue in the panel", async () => {
  ws.onopen!();
  const join = ws.last("join")!;
  assert.deepEqual([join.playerId, join.stream], ["1001", true]);
  ws.reply("join", {
    type: "state",
    seq: 1,
    epoch: 1,
    protocol: 2,
    playerId: "1001",
    features: ["requests", "commands", "emotes", "mentions", "quiz", "about"],
    channel: {
      activity: "offline",
      recording: null,
      infoVersion: 1,
      viewers: 3,
      name: "MockStreamer",
    },
    chat: {
      settings: { enabled: true, slowMode: 0, linksAllowed: true },
      pinned: null,
      poll: null,
    },
    you: { id: "2003", name: "Viewer Val", role: "viewer", canChat: true },
  });
  ws.reply("chatHistory", {
    type: "chatHistory",
    messages: [
      message(
        1,
        { id: "2001", name: "Mod Mia", role: "moderator" },
        "hi @Viewer Val",
      ),
      message(
        2,
        { id: "2002", name: "Bo" },
        "see https://beatleader.com/u/1 ok",
      ),
    ],
    hasMore: false,
  });
  ws.reply("channelInfo", {
    type: "channelInfo",
    version: 1,
    about: {
      description: "About me",
      links: [{ title: "Site", url: "https://example.com/" }],
    },
    commands: COMMANDS,
    emotes: [],
    globalEmotes: [],
    requests: { enabled: true, open: true },
  });
  ws.reply("getQueue", {
    type: "queue",
    enabled: true,
    open: true,
    current: null,
    items: [
      {
        id: "r1",
        key: "25f",
        songName: "Song",
        mapper: "M",
        difficulty: "Expert",
        duration: 200,
        requestedBy: { id: "2002", name: "Bo", avatar: "" },
        status: "waiting",
      },
    ],
    history: [],
    totalDuration: 200,
  });
  await settle();
  assert.equal(live.info().card, "offline");
  assert.equal(text(".liveCardTitle"), "MockStreamer is offline");
  assert.equal(text(".lcName"), "MockStreamer");
  assert.equal(text(".lcSub"), "Offline · 3 watching");
  assert.deepEqual(
    $$(".lcMsg").map((row) => row.dataset.id),
    ["m1", "m2"],
  );
  assert.equal(
    text('.lcMsg[data-id="m2"] .lcUrl'),
    "https://beatleader.com/u/1",
  );
  assert.ok(!$(".lcInputRow")!.hidden && $(".lcLogin")!.hidden);
  assert.deepEqual(
    $$(".lcTab").map((tab) => [tab.textContent, tab.hidden]),
    [
      ["Chat", false],
      ["Queue · 1", false],
      ["About", false],
    ],
  );
  assert.equal(text(".liveViewers"), "3");
  assert.ok(
    $(".lcActions") === null ||
      !$$(".lcAct").some((b) => b.textContent === "Ban"),
    "a viewer has no moderation actions",
  );
});

test("a name's menu opens on its click and stays; Mention adds the name", async () => {
  const name = $('.lcMsg[data-id="m1"] .lcUser')!;
  name.click();
  await settle();
  const menu = $(".lcMenu")!;
  assert.ok(
    !menu.hidden,
    "the menu stays open after the document hears the click",
  );
  assert.equal(text(".lcMenuHead"), "Mod Mia · moderator");
  const items = $$(".lcMenuItem");
  assert.deepEqual(
    items.map((b) => b.textContent),
    ["Mention", "Reply", "Profile"],
  );
  items[0].click();
  await settle();
  assert.ok(menu.hidden);
  assert.equal(($(".lcInput") as HTMLInputElement).value, "@Mod Mia ");
  name.click();
  await settle();
  dom.window.document.body.click();
  await settle();
  assert.ok(menu.hidden, "a click elsewhere closes it");
});

test("the composer: the ! dropdown, a pick with the keyboard, a send", async () => {
  const input = $(".lcComposer .lcInput") as HTMLInputElement;
  type(input, "!d");
  await settle();
  assert.ok(!$(".lcDrop")!.hidden);
  assert.deepEqual(
    $$(".lcDropItem").map((b) => [
      b.querySelector(".lcCmd")!.textContent,
      b.classList.contains("at"),
    ]),
    [["!discord", true]],
  );
  key(input, { key: "Enter" });
  await settle();
  assert.equal(input.value, "!discord ");
  assert.ok($(".lcDrop")!.hidden);
  assert.equal(text(".lcCount"), "");
  key(input, { key: "Enter" });
  await settle();
  assert.deepEqual(ws.last("chat")!.text, "!discord");
  ws.reply("chat", { type: "ok" });
  await settle();
  assert.equal(input.value, "");
});

test("a reply from a message: the composer says to whom; Escape drops it", async () => {
  $('.lcMsg[data-id="m2"] .lcUser')!.click();
  await settle();
  $$(".lcMenuItem")
    .find((b) => b.textContent === "Reply")!
    .click();
  await settle();
  assert.equal(
    text(".lcReplyTo span"),
    "↳ Replying to Bo: see https://beatleader.com/u/1 ok",
  );
  assert.equal(
    ($(".lcComposer .lcInput") as HTMLInputElement).placeholder,
    "Reply to Bo",
  );
  key($(".lcComposer .lcInput")!, { key: "Escape" });
  await settle();
  assert.ok($(".lcReplyTo")!.hidden);
});

test("a poll: its card, a vote; a new message while the chat is hidden counts unread", async () => {
  const now = Date.now();
  ws.event({
    type: "poll",
    seq: 5,
    poll: {
      id: "p1",
      kind: "poll",
      question: "Best?",
      status: "active",
      options: [
        { id: 0, text: "A", votes: 1 },
        { id: 1, text: "B", votes: 0 },
      ],
      totalVotes: 1,
      endsAt: now + 60000,
      myVote: null,
    },
  });
  await settle();
  assert.ok(!$(".lcPoll")!.hidden);
  assert.equal(text(".lcPoll .lcQ"), "Best?1:00 left ▴");
  const options = $$(".lcOpt");
  assert.deepEqual(
    options.map((o) => o.querySelector(".lcPct")!.textContent),
    ["1 · 100%", "0 · 0%"],
  );
  options[1].click();
  assert.deepEqual(
    [ws.last("vote")!.pollId, ws.last("vote")!.option],
    ["p1", 1],
  );
  key(dom.window.document.body, { code: "KeyC", key: "c" });
  await settle();
  assert.ok($("#liveChat")!.hidden);
  assert.equal(localStorage.getItem("liveChatHidden"), "1");
  assert.ok(
    !dom.window.document.documentElement.classList.contains("liveChatOpen"),
  );
  ws.event({
    type: "chat",
    seq: 6,
    message: message(6, { id: "2002", name: "Bo" }, "new one"),
  });
  await settle();
  assert.equal(text(".lcBadge"), "1");
  assert.ok(!$(".lcBadge")!.hidden);
  $(".lcButton")!.click();
  await settle();
  assert.ok(!$("#liveChat")!.hidden && $(".lcBadge")!.hidden);
  key($(".lcComposer .lcInput")!, { code: "KeyC", key: "c" });
  await settle();
  assert.ok(!$("#liveChat")!.hidden, "typing c in the composer is no hotkey");
});

test("the Queue tab: the waiting request, a request sent", async () => {
  $$(".lcTab")[1].click();
  await settle();
  assert.ok($(".lcView")!.hidden && !$(".lcQueueView")!.hidden);
  assert.equal(text(".lcQueueState"), "Open");
  assert.deepEqual(
    $$(".lcReq .lcReqSong").map((a) => a.textContent),
    ["Song"],
  );
  const box = $(".lcQueueBox .lcInput") as HTMLInputElement;
  type(box, "https://beatsaver.com/maps/3bef7");
  $(".lcQueueBox .lcSend")!.click();
  assert.deepEqual(ws.last("request"), {
    action: "request",
    key: "3bef7",
    requestId: ws.last("request")!.requestId,
  });
  ws.reply("request", { type: "ok" });
  await settle();
  assert.equal(text(".lcQueueBox .lcOk"), "Requested: it joins the queue.");
  assert.equal(box.value, "");
  $$(".lcTab")[2].click();
  await settle();
  assert.equal(text(".lcAboutText"), "About me");
  assert.equal(
    $(".lcAboutLink")!.getAttribute("title"),
    "https://example.com/",
  );
});

test("a moderator: the drawer, a setting, a poll started, a command saved", async () => {
  // a running poll keeps New poll off
  ws.event({ type: "poll", seq: 7, poll: null });
  ws.event({
    type: "you",
    seq: 8,
    you: { id: "2003", name: "Viewer Val", role: "moderator", canChat: true },
  });
  await settle();
  const gear = $$(".lcHead .lcIcon")[0];
  assert.ok(!gear.hidden && $(".liveMod")!.hidden);
  gear.click();
  ws.reply("modList", {
    type: "modList",
    moderators: [{ id: "2001", name: "Mod Mia", role: "moderator" }],
    vips: [],
    timeouts: [],
    bans: [],
  });
  await settle();
  assert.ok(!$(".liveMod")!.hidden && gear.classList.contains("on"));
  assert.deepEqual(
    $$(".liveMod > .lcSec").map((s) => s.textContent),
    [
      "Chat settings",
      "Song requests",
      "Commands",
      "Emotes",
      "Moderators and VIPs",
      "Timeouts and bans",
      "Moderation log",
    ],
  );
  assert.deepEqual(
    $$(".liveMod .lcPerson .lcPersonName").map((s) => s.textContent),
    ["Mod Mia"],
  );
  const friends = $$(".liveMod label.lcRow")
    .find((l) => l.textContent === "Friends only")!
    .querySelector("input")!;
  friends.click();
  assert.equal(ws.last("chatSettings")!.friendsOnly, true);
  $$(".liveMod .lcBtn")
    .find((b) => b.textContent === "New poll / quiz")!
    .click();
  await settle();
  const form = $(".liveMod .lcPollForm")!;
  const [question, first, second] = [
    ...form.querySelectorAll("input.lcInput"),
  ] as HTMLInputElement[];
  type(question, "Who wins?");
  type(first, "A");
  type(second, "B");
  [...form.querySelectorAll("button")]
    .find((b) => b.textContent === "Start the poll")!
    .click();
  const poll = ws.last("createPoll")!;
  assert.deepEqual(
    [poll.question, poll.options, poll.duration],
    ["Who wins?", ["A", "B"], 60],
  );
  ws.reply("createPoll", { type: "ok" });
  await settle();
  assert.equal(
    $(".liveMod .lcSeg"),
    null,
    "the form closes once the poll started",
  );
  $$(".liveMod .lcBtn")
    .find((b) => b.textContent === "New command")!
    .click();
  await settle();
  const editor = $$(".liveMod .lcPollForm")[0];
  type(
    editor.querySelector('input[placeholder="!name"]') as HTMLInputElement,
    "Rules",
  );
  const reply = editor.querySelector("textarea")!;
  reply.value = "Be nice";
  reply.dispatchEvent(new dom.window.Event("input", { bubbles: true }));
  [...editor.querySelectorAll("button")]
    .find((b) => b.textContent === "Save")!
    .click();
  const saved = ws.last("setCommand")!;
  assert.deepEqual(
    [saved.name, saved.kind, saved.response, saved.cooldown],
    ["!rules", "text", "Be nice", 10],
  );
  ws.reply("setCommand", { type: "ok" });
  await settle();
  assert.equal(text(".liveMod .lcOk"), "!rules saved.");
  assert.ok($$(".liveMod .lcBtn").some((b) => b.textContent === "New command"));
});

test("leaving the live view removes its UI and the page classes", () => {
  live.stop();
  for (const selector of [
    "#liveButton",
    "#liveCard",
    "#liveUpNext",
    "#liveChat",
    ".liveMod",
    ".lcMenu",
    ".lcButton",
    ".lcMarks",
  ])
    assert.equal($(selector), null, selector);
  const root = dom.window.document.documentElement.classList;
  assert.ok(
    !root.contains("live") &&
      !root.contains("liveMenu") &&
      !root.contains("liveChatOpen"),
  );
});
