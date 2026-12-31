// What an anticheat file says, in the shape the Inspect panel shows. The files come from outside: every field is read
// as if it could be missing.
import type { AnticheatFile, AnticheatFileKind } from "./container.ts";

export type Severity = "critical" | "warning" | "notice" | "info";

export type Hand = 0 | 1 | 2;

export interface MarkNote {
  time: number;
  line: number;
  layer: number;
  color: number;
  direction: number;
}

export interface Mark {
  kind: "note" | "swing" | "turn" | "frame" | "stretch";
  time: number;
  end: number;
  hand: Hand | null;
  note: MarkNote | null;
  label: string;
}

export interface Finding {
  key: string;
  severity: Severity;
  title: string;
  detail: string;
  marks: Mark[];
  // how many places there were: the file keeps the first of them
  total: number;
}

export interface Recording {
  name: string;
  // which leaderboard's play it is, and what was recorded
  detail: string;
  color: string;
  tarf: Uint8Array;
  findings: Finding[];
}

export interface Inspected {
  kind: AnticheatFileKind;
  title: string;
  summary: string;
  // two recordings of one play: the hands (ScoreSaber) and the sabers (BeatLeader)
  samePlay: boolean;
  facts: [string, string][];
  recordings: Recording[];
  // the recording to play first
  main: number;
}

// apart for the color blind too: lightness and hue differ
export const RECORDING_COLORS = [
  "#f3f3f7",
  "#ffb02e",
  "#3dc9ff",
  "#8be36b",
  "#ff7ac2",
  "#b79bff",
  "#ffe45c",
  "#5ce0c0",
];

const SEVERITIES: Severity[] = ["critical", "warning", "notice", "info"];
const KINDS: Mark["kind"][] = ["note", "swing", "turn", "frame", "stretch"];
const SOURCES: Record<string, string> = {
  beatleader: "BeatLeader",
  scoresaber: "ScoreSaber",
  accsaber: "AccSaber",
  tournamentassistant: "TournamentAssistant",
};

type Fields = Record<string, unknown>;

const fields = (value: unknown): Fields =>
  value !== null && typeof value === "object" && !Array.isArray(value)
    ? (value as Fields)
    : {};

const list = (value: unknown): unknown[] => (Array.isArray(value) ? value : []);

const text = (value: unknown): string =>
  typeof value === "string" ? value : "";

const sentence = (words: string): string =>
  words.charAt(0).toUpperCase() + words.slice(1);

const number = (value: unknown): number | null =>
  typeof value === "number" && Number.isFinite(value) ? value : null;

function markOf(value: unknown): Mark | null {
  const mark = fields(value);
  const time = number(mark.time);
  if (time === null) return null;
  const note = fields(mark.note);
  const hand = number(mark.hand);
  return {
    kind: KINDS.find((kind) => kind === mark.kind) ?? "frame",
    time,
    end: Math.max(time, number(mark.end) ?? time),
    hand: hand === 0 || hand === 1 || hand === 2 ? hand : null,
    note:
      number(note.time) === null
        ? null
        : {
            time: number(note.time)!,
            line: number(note.line) ?? 0,
            layer: number(note.layer) ?? 0,
            color: number(note.color) ?? 0,
            direction: number(note.direction) ?? 8,
          },
    label: sentence(text(mark.label)),
  };
}

export function findingsOf(value: unknown): Finding[] {
  // older reports also list the cuts closest to the game's limits, which break no rule
  const findings = list(value)
    .map(fields)
    .filter((finding) => finding.aid !== true);
  return findings.map((finding, i) => {
    const marks = list(finding.marks)
      .map(markOf)
      .filter((mark) => mark !== null);
    return {
      key: `${text(finding.id) || "finding"}-${i}`,
      severity:
        SEVERITIES.find((severity) => severity === finding.severity) ?? "info",
      title: text(finding.title) || "Finding",
      detail: text(finding.detail),
      marks,
      total: Math.max(marks.length, number(finding.markTotal) ?? 0),
    };
  });
}

const sourceName = (source: unknown): string =>
  SOURCES[text(source).toLowerCase()] ?? text(source);

function songOf(play: Fields): string {
  return [text(play.song), text(play.difficulty).replace("Plus", "+")]
    .filter(Boolean)
    .join(" · ");
}

function percent(accuracy: unknown): string {
  const value = number(accuracy);
  return value === null ? "" : `${(value * 100).toFixed(2)}%`;
}

const detailOf = (play: Fields): string =>
  [sourceName(play.source), percent(play.accuracy), text(play.hmd)]
    .filter(Boolean)
    .join(" · ");

const millimetres = (value: number): string =>
  value >= 100 ? `${(value / 10).toFixed(1)} cm` : `${value.toFixed(1)} mm`;

const VERDICTS: Record<string, string> = {
  movedAtCuts: "The sabers were away from the hands when they cut the notes.",
  moved: "The sabers left the hands between cuts.",
  differentPlays: "One score, but the two recordings are not one play.",
};

function recordingFacts(recordings: Fields): [string, string][] {
  const facts: [string, string][] = [];
  const cuts = fields(recordings.cuts);
  const [checked, moved] = [number(cuts.checked), number(cuts.moved)];
  if (checked !== null && moved !== null)
    facts.push(["Cuts away from the hand", `${moved} of ${checked}`]);
  const furthest = number(cuts.maxMm);
  if (furthest !== null)
    facts.push(["Furthest at a cut", millimetres(furthest)]);
  const offPlane = number(cuts.offPlane);
  if (offPlane !== null)
    facts.push(["Cuts off the hand's plane", String(offPlane)]);
  list(recordings.perHand).forEach((entry, hand) => {
    const largest = number(fields(entry).maxMm);
    if (largest !== null && hand < 2)
      facts.push([
        hand ? "Right tip, furthest" : "Left tip, furthest",
        millimetres(largest),
      ]);
  });
  return facts;
}

function comparisonOf(file: AnticheatFile, json: Fields): Inspected {
  const map = fields(json.map);
  const recordings = fields(json.recordings);
  const samePlay = Object.keys(recordings).length > 0;
  const players = list(json.players).map(fields);
  const sabers = samePlay ? (number(recordings.sabers) ?? 1) : 0;
  const pairs = list(json.pairs).map(fields);
  const facts = samePlay
    ? recordingFacts(recordings)
    : pairs.slice(0, 6).flatMap((pair): [string, string][] => {
        const name = (index: unknown) =>
          text(fields(players[number(index) ?? -1]).playerName) || "?";
        const closer = number(pair.closerThan);
        return closer === null
          ? []
          : [
              [
                `${name(pair.a)} and ${name(pair.b)}`,
                `closer than ${(closer * 100).toFixed(1)}% of pairs`,
              ],
            ];
      });
  return {
    kind: "comparison",
    title: songOf(map) || text(json.title) || "Comparison",
    summary: samePlay
      ? (VERDICTS[text(recordings.verdict)] ?? "Two recordings of one play.")
      : `${file.recordings.length} plays of one map.`,
    samePlay,
    facts,
    recordings: file.recordings.map((tarf, i) => {
      const play = players[i] ?? {};
      return {
        name: samePlay
          ? sourceName(play.source) || `Recording ${i + 1}`
          : text(play.playerName) || `Player ${i + 1}`,
        detail: !samePlay
          ? detailOf(play)
          : play.recorded === "hands"
            ? "Hand positions"
            : "Saber positions",
        color: RECORDING_COLORS[i % RECORDING_COLORS.length],
        tarf,
        findings: findingsOf(play.findings),
      };
    }),
    main: Math.min(Math.max(0, sabers), file.recordings.length - 1),
  };
}

export function inspectedOf(file: AnticheatFile): Inspected {
  const json = fields(file.json);
  if (file.kind === "comparison") return comparisonOf(file, json);
  const play = fields(json.replay);
  const cut = file.kind === "cut";
  return {
    kind: file.kind,
    title: songOf(play),
    summary: cut ? "One flagged cut, looped." : text(json.summary),
    samePlay: false,
    facts: [],
    recordings: [
      {
        name: text(play.playerName),
        detail: detailOf(play),
        color: RECORDING_COLORS[0],
        tarf: file.recordings[0],
        findings: findingsOf(json.findings),
      },
    ],
    main: 0,
  };
}
