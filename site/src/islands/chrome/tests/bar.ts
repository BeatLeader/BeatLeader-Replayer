import assert from "node:assert/strict";
import { test } from "node:test";
import { $, click, dom, settle, startup } from "./harness.ts";

test("the chips and their cards follow the score and the map", async () => {
  const { ui } = startup("production");
  const info = ui.info;
  info.score({
    leaderboardId: "lb1",
    song: {
      name: "MOSHI",
      subName: "Remix",
      author: "Pegboard Nerds",
      mapper: "Huh",
      cover: "cover.png",
      hash: "abc",
    },
    modifiers: "FS,NF",
    player: {
      id: "7",
      name: "Pandita",
      avatar: "a.png",
      country: "AR",
      rank: 1234,
      pp: 10000,
    },
    difficulty: {
      stars: 9.5,
      status: 3,
      notes: 1000,
      nps: 7.5,
      njs: 18,
      bombs: 3,
    },
    accuracy: 0.9512,
    pp: 512.3,
    missedNotes: 2,
    badCuts: 0,
    pauses: 0,
  });
  info.session({ songName: "x", bpm: 150 }, "Standard", "ExpertPlus");
  await settle();
  assert.equal($("#songChip").className, "chip");
  assert.equal($("#songName").textContent, "MOSHI");
  assert.equal($("#songSubTitle").textContent, "Remix");
  assert.equal($("#songDifficulty").textContent, "Expert+");
  assert.equal($("#songMapper").title, "Mapped by Huh");
  assert.equal($("#playerName").textContent, "Pandita");
  assert.equal($("#playerSub").textContent, "95.12% · 512.30pp");
  assert.equal(
    ($("#playerCountry") as HTMLImageElement).getAttribute("src"),
    "assets/flags/ar.png",
  );
  assert.equal($("#songCardBody").children.length, 0);
  $("#songChip").dispatchEvent(new dom.window.Event("pointerenter"));
  $("#playerChip").dispatchEvent(new dom.window.Event("focusin"));
  await settle();
  assert.equal(
    $("#songCardBody .cardTitle a")!.getAttribute("href"),
    "https://beatleader.xyz/leaderboard/global/lb1",
  );
  assert.equal(
    $("#songCardBody .cardSub").textContent,
    "Remix · Pegboard Nerds",
  );
  assert.deepEqual(
    [...$("#songCardBody").querySelectorAll(".badge")].map(
      (b) => b.textContent,
    ),
    ["Expert+", " 9.50", "Ranked"],
  );
  assert.deepEqual(
    [...$("#songCardBody").querySelectorAll(".mapStat")].map(
      (l) => l.textContent,
    ),
    [
      "Notes: 1,000|7.50 NPS",
      "BPM: 150",
      "NJS: 18.00|28.80 default JD",
      "Bombs: 3",
    ],
  );
  assert.equal(
    $("#playerCardBody .cardSub").textContent,
    " AR · #1 234 · 10000.00pp",
  );
  assert.deepEqual(
    [...$("#playerCardBody").querySelectorAll(".badge")].map(
      (b) => b.textContent,
    ),
    ["FS", "NF"],
  );
  assert.equal($("#playerCardBody .stat.bad b")!.textContent, "2");
  assert.equal(dom.window.document.title, "Replay | Pandita | MOSHI");
  info.reset();
  await settle();
  assert.equal($("#songChip").className, "chip empty");
  assert.equal($("#songCardBody").children.length, 0);
});

test("the bar: play, time, the hidden objects pill, Skip intro and the random replay", async () => {
  const { ui, calls } = startup("production");
  click($("#controlsPause"));
  assert.deepEqual(calls.at(-1), ["togglePlay"]);
  ui.loaded();
  ui.update(65.4, {
    duration: 120,
    playing: true,
    buffered: { fraction: 0.5, title: "Loaded: x" },
  });
  ui.setHiddenObjects(["notes", "decor"], false);
  ui.introView.kind = "outro";
  ui.randomView.shown = true;
  ui.randomView.countdown = "Next in 9 sec...";
  // microtasks only: the random replay's own 100 ms watch hides its box again away from the end
  for (let i = 0; i < 3; i++) await Promise.resolve();
  assert.ok($("#controls").classList.contains("challengeLoaded"));
  assert.ok($("#controlsPause").classList.contains("pause"));
  assert.equal($("#songTime").textContent, "1:05 / 2:00");
  assert.equal($("#playhead").style.width, "54.5%");
  assert.equal(parseFloat($("#timelineBuffered").style.width), 50);
  assert.equal($("#timelineTrack").title, "Loaded: x");
  assert.equal(($("#hiddenObjects") as HTMLButtonElement).hidden, false);
  assert.equal(
    $("#hiddenObjectsText").textContent,
    "Notes, decorative walls hidden",
  );
  assert.equal($("#skipIntro").style.display, "block");
  assert.equal($("#skipIntro").textContent, "Skip outro (i)");
  assert.equal($("#randomReplay").style.display, "flex");
  assert.equal($("#randomReplayNext").textContent, "Next in 9 sec...");
  ui.showBackToPreview(true);
  await settle();
  click($("#backToPreview"));
  assert.deepEqual(calls.at(-1), ["backToPreview"]);
});
