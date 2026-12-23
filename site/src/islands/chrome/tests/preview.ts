import assert from "node:assert/strict";
import { test } from "node:test";
import {
  $,
  click,
  dom,
  icons,
  lastPath,
  modules,
  settle,
  startup,
} from "./harness.ts";

test("the map preview chip, its picker and the Notes toggle; the leaderboard button", async () => {
  const { ui, calls } = startup("production");
  let choice: "cut" | "pass" | "zen" = "cut";
  const preview = new modules.production.PreviewUi(ui, {
    difficulty: (mode, difficulty) =>
      calls.push(["difficulty", mode, difficulty]),
    notes: (c) => (choice = c),
    notesChoice: () => choice,
  });
  const board = new modules.production.MapLeaderboard(ui, {
    target: () => null,
    open() {},
    current: () => null,
    preview() {},
    prefetch() {},
    href: (id) => `?scoreId=${id}`,
  });
  assert.deepEqual(
    [...$("#infoChips").children].map((el) => el.id),
    [
      "backToPreview",
      "songChip",
      "playerChip",
      "previewChip",
      "mapLeaderboard",
    ],
  );
  preview.load(true);
  await settle();
  // a characteristic's icon is BeatLeader's mask, the cube without one
  assert.equal(
    lastPath($("#previewChip .previewBadge > svg.icon")!.innerHTML),
    lastPath(icons.note),
  );
  preview.difficulties(
    [
      {
        characteristic: "Standard",
        difficulties: [
          { difficulty: "Hard" },
          { difficulty: "ExpertPlus", label: "Hardest" },
        ],
      },
      {
        characteristic: "Lawless",
        difficulties: [{ difficulty: "ExpertPlus" }],
      },
    ],
    { characteristic: "Standard", difficulty: "Hard" },
  );
  await settle();
  assert.equal(($("#previewChip") as HTMLElement).hidden, false);
  assert.equal($("#previewDifficulty").textContent, "Hard · Standard");
  assert.equal(
    $("#previewChip .previewBadge > .modeIcon")!.getAttribute("style"),
    "--icon: url('https://replays.example/assets/characteristics/standard.svg');",
  );
  assert.equal(($("#previewPicker") as HTMLElement).hidden, false);
  assert.equal(
    dom.window.document.activeElement,
    $("#previewPicker .previewDiff.on"),
  );
  assert.deepEqual(
    [...$("#previewPicker").querySelectorAll(".previewDiff")].map(
      (b) => /grid-column: (\d)/.exec(b.getAttribute("style")!)![1],
    ),
    ["1", "2", "2"],
  );
  click($('#previewPicker .previewDiff[data-mode="Lawless"]'));
  await settle();
  assert.deepEqual(calls.at(-1), ["difficulty", "Lawless", "ExpertPlus"]);
  assert.equal(($("#previewPicker") as HTMLElement).hidden, true);
  click($('#previewNotes button[data-notes="pass"]'));
  await settle();
  assert.equal(choice, "pass");
  assert.deepEqual(
    [...$("#previewNotes").querySelectorAll("button")].map((b) =>
      b.getAttribute("aria-pressed"),
    ),
    ["false", "true", "false"],
  );
  board.show(true);
  await settle();
  click($("#mapLeaderboard .lbButton"));
  await settle();
  assert.ok($("#mapLeaderboard").classList.contains("open"));
  assert.equal(
    $("#mapLeaderboard .lbEmpty").textContent,
    "A map without its BeatSaver hash (a zip or your own folder) has no BeatLeader leaderboard here.",
  );
  dom.window.document.dispatchEvent(
    new dom.window.MouseEvent("pointerdown", { bubbles: true }),
  );
  await settle();
  assert.ok(!$("#mapLeaderboard").classList.contains("open"));
});
