import assert from "node:assert/strict";
import { test } from "node:test";
import {
  $,
  MAPS,
  MAPS_URL,
  REPLAYS_URL,
  SCORES,
  dom,
  icons,
  json,
  main,
  requests,
  responses,
  settle,
} from "./harness.ts";

test("show: the background, the tab’s list loading, then its cards", async () => {
  responses.set(MAPS_URL, json(MAPS));
  main.page.show();
  assert.ok(dom.window.document.body.classList.contains("startShown"));
  assert.equal(main.page.visible, true);
  assert.deepEqual(
    requests.map((url) => url.replace(/date_from=\d+/, "date_from=*")),
    [MAPS_URL],
  );
  const weekAgo = Math.floor(Date.now() / 1000) - 7 * 86400;
  assert.ok(
    Math.abs(Number(/date_from=(\d+)/.exec(requests[0])![1]) - weekAgo) < 5,
  );
  await settle();
  assert.equal(main.shots[0][0], main.page.background);
  const background = $("#startBgImage");
  assert.deepEqual(
    [
      background.getAttribute("src"),
      background.dataset.env,
      background.classList.contains("shown"),
    ],
    ["origins-l.webp", "Origins", true],
  );
  const items = $("#startItems");
  assert.equal(items.getAttribute("aria-busy"), "false");
  const cards = [
    ...items.querySelectorAll("a.startItem"),
  ] as HTMLAnchorElement[];
  assert.deepEqual(
    cards.map((a) => [
      a.getAttribute("href"),
      a.dataset.kind,
      a.dataset.hash,
      a.getAttribute("role"),
    ]),
    [
      ["?hash=abc123", "map", "abc123", "listitem"],
      ["?hash=def456", "map", "def456", "listitem"],
    ],
  );
  const first = cards[0];
  assert.equal(first.querySelector(".startCover")!.tagName, "SPAN");
  assert.deepEqual(
    [...first.querySelectorAll(".startText > span")].map((s) => [
      s.className,
      s.textContent,
    ]),
    [
      ["startSong", "Map A"],
      ["startSub", "Mapper M"],
      ["startSub", "2 difficulties"],
    ],
  );
  assert.equal(
    cards[1].querySelector(".startText > span:last-child")!.textContent,
    "1 difficulty",
  );
  const stat = first.querySelector(".startStat")!;
  assert.deepEqual(
    [
      stat.getAttribute("title"),
      stat.textContent,
      stat.querySelector("svg")!.getAttribute("class"),
    ],
    ["1520 plays this week", "1.5k", "icon"],
  );
  assert.equal(
    stat.querySelector("svg")!.innerHTML.replace(/<!---->/g, ""),
    icons.play.replace(/\/>/g, "></path>"),
  );
});

test("the Replays tab: its hint, title and score cards", async () => {
  responses.set(REPLAYS_URL, json(SCORES));
  $("#startTabReplays").click();
  assert.equal(localStorage.getItem("bsr.startTab"), "replays");
  await settle();
  assert.equal($("#startPage").dataset.tab, "replays");
  assert.equal(
    $("#startListTitle").textContent,
    "Most viewed replays · past 2 weeks",
  );
  assert.equal($(".startSource").hidden, true);
  assert.equal(
    $("#startInput").getAttribute("placeholder"),
    "Score id or link",
  );
  assert.equal(
    $("#startFileInput").getAttribute("accept"),
    ".bsor,.bsortemp,.tarf,.zip,.bplist,.bsorlist",
  );
  assert.equal(requests.length, 2);
  const [a, b] = [
    ...$("#startItems").querySelectorAll("a.startItem"),
  ] as HTMLAnchorElement[];
  assert.deepEqual(
    [a.getAttribute("href"), a.dataset.kind, a.dataset.id],
    ["?scoreId=101", "score", "101"],
  );
  assert.deepEqual(
    [
      (a.querySelector("img.startCover") as HTMLImageElement).getAttribute(
        "src",
      ),
      a.querySelector("img.startCover")!.getAttribute("loading"),
      a.querySelector("img.startCover")!.getAttribute("referrerpolicy"),
    ],
    ["https://cdn.example/a.png", "lazy", "no-referrer"],
  );
  const sub = a.querySelector(".startSub")!;
  assert.equal(
    sub.textContent!.replace(/\s+/g, " ").trim(),
    "Mapper A · Expert+ Lawless",
  );
  assert.equal(
    sub.querySelector(".diffBadge")!.getAttribute("data-diff"),
    "ExpertPlus",
  );
  assert.deepEqual(
    [
      a.querySelector(".startAvatar")!.getAttribute("src"),
      a.querySelector(".startName")!.textContent,
      a.querySelector(".startAcc")!.textContent,
    ],
    ["https://cdn.example/pa.png", "Player A", "95.12%"],
  );
  assert.deepEqual(
    [
      a.querySelector(".startStat")!.getAttribute("title"),
      a.querySelector(".startStat")!.textContent,
    ],
    ["12345 views", "12k"],
  );
  assert.equal(b.querySelector(".startSub")!.textContent!.trim(), "Hard");
  assert.equal(b.querySelector(".startMode"), null);
  assert.equal(b.querySelector(".startAvatar"), null);
  assert.deepEqual(
    [
      b.querySelector(".startSong")!.textContent,
      b.querySelector(".startAcc")!.textContent,
      b.querySelector(".startCover")!.tagName,
    ],
    ["Song <B>", "", "SPAN"],
  );
});

test("a card opens in place; with a modifier the link’s own way", () => {
  const card = $("#startItems a.startItem");
  // whether the island prevented the link; jsdom has no navigation
  const prevented: boolean[] = [];
  const stop = (event: Event) => (
    prevented.push(event.defaultPrevented),
    event.preventDefault()
  );
  dom.window.addEventListener("click", stop);
  card.dispatchEvent(
    new dom.window.MouseEvent("click", {
      bubbles: true,
      cancelable: true,
      ctrlKey: true,
    }),
  );
  card.dispatchEvent(
    new dom.window.MouseEvent("click", {
      bubbles: true,
      cancelable: true,
      button: 1,
    }),
  );
  card.dispatchEvent(
    new dom.window.MouseEvent("click", { bubbles: true, cancelable: true }),
  );
  dom.window.removeEventListener("click", stop);
  assert.deepEqual(prevented, [false, false, true]);
  assert.deepEqual(main.calls.splice(0), [
    ["openQuery", { kind: "score", scoreId: "101" }],
  ]);
});
