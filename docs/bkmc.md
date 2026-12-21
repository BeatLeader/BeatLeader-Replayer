# Moment compilations (.bkmc)

A `.bkmc` file is a sequence of clips cut out of TARF recordings: highlights of a match such as misses, bad cuts, bombs and walls. Each clip is its own small TARF recording, so every clip keeps the player, colors, HitScoreVisualizer profile and saber it was recorded with, even when one player's clips come from different plays. The viewer reads the whole file and every clip's recording before the first clip plays, then plays the clips one after another.

Open one with `?bkmc=<URL>` (or a `link` ending in `.bkmc`), the file picker, a dropped file, or the `compilation` source of the [browser messages](postmessage_protocol.md#compilations).

## Container

All numbers are little endian.

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 4 | `BKMC` |
| 4 | 2 | Major version, 1 |
| 6 | 2 | Minor version, 0. Readers accept any minor version of their major version. |
| 8 | 4 | Manifest length in bytes |
| 12 | manifest length | Manifest, UTF-8 JSON |
| 12 + manifest length | rest | Data section: the clips' recordings |

A file may be at most 256 MiB, its manifest 4 MiB, and it holds 1 to 512 clips.

## Manifest

```json
{
  "title": "Match 12",
  "clips": [
    {
      "id": "8f1c…",
      "kind": "miss",
      "label": "Miss at 412 combo",
      "time": 83.21,
      "start": 78.21,
      "end": 85.21,
      "player": {"id": "76561198000000000", "name": "Player"},
      "map": {"hash": "547697D4…", "characteristic": "Standard", "difficulty": "ExpertPlus", "name": "Song"},
      "replay": {"offset": 0, "length": 61234},
      "settings": {"hidePlatform": true}
    }
  ]
}
```

| Field | Required | Meaning |
| --- | --- | --- |
| `clips[].id` | no | A name for the clip, unique within the file; its index when absent. |
| `clips[].kind` | no | What happens, such as `miss`, `badCut`, `bomb` or `wall`. Free text; `moment` when absent. |
| `clips[].time` | yes | The moment itself, in song seconds. |
| `clips[].start`, `clips[].end` | yes | What plays, in song seconds. `end` is after `start`. |
| `clips[].replay` | yes | `offset` and `length` of the clip's TARF recording in the data section. |
| `clips[].settings` | no | Viewer settings while the clip plays (the keys `replayx:ready.settings` lists). They are put back when the clip ends; keys this viewer doesn't know are ignored. |
| `clips[].label`, `player`, `map` | no | Shown to the embedder as they are. |

Every other field of a clip, and every top-level field other than `clips`, is kept and passed back to the embedder unchanged (clip fields in `replayx:clip` and `state.compilation.clip`), so a writer can add its own data without a new version.

## Clip recordings

Each clip's recording is a complete [TARF](tarf.md) v1 file and plays on its own as a `.tarf`. A writer normally keeps only what lies within the clip and one second either side:

- motion blocks overlapping `[start - 1, end + 1]` and the events in it, without a footer;
- optionally the map: the recorded difficulty with only the objects in that window (lighting state, rotations and BPM changes from before it kept), and the song with silence outside the window, so song time and file time stay the same;
- when the notes before the window are left out of both the recording and the map, the score, combo, multiplier and energy at the window's start, so the HUD carries on from where the play was. This is the header extension `bsor.custom-data/replayx:start-state` (version 1), JSON:

```json
{"score": 51230, "maxScore": 55890, "combo": 412, "maxCombo": 412, "mistakes": 2,
 "multiplier": 8, "multiplierProgress": 0, "maxMultiplier": 8, "energy": 0.85, "fcScore": 51230}
```

`multiplierProgress` counts notes toward the next multiplier; `maxMultiplier` is the multiplier a full combo would have reached (8 when absent); `fcScore` is the score a full combo would have had (the score when absent). Any TARF or BSOR recording may carry this state, not only a compilation's.

A clip without an embedded map downloads it by hash, like any TARF. Its recording must then keep every note and wall event before the window, so the score is counted from the start of the play.

## Playback

Clips play in order from `start` to `end`, then the next one loads; after the last, the compilation starts over unless `loop` is false. Each clip is one load with its own map, song and player settings, so there is a short load between clips. Seeking stays within the current clip, and the `clip` command jumps between them. The page's own loop and random replay are off while a compilation plays.

The compositor does not play compilations; open them in the single viewer.
