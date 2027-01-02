# Anticheat files and the Inspect tool

The Inspect tool shows how a play's cuts met the notes: which ones passed outside the hitbox, against the arrow, too slowly or with the wrong saber. It works on any recorded replay, from the pointer button in the control bar. BeatKhana's anticheat files open in it with what they add: a report's findings, or other recordings to compare with.

## The files

| File | Magic | Content |
| --- | --- | --- |
| `.bkacr` | `BKAC` | One replay with its report |
| `.bkaccmp` | `BKCM` | Two to eight recordings compared: several players on one map, or one play as ScoreSaber and BeatLeader recorded it |
| `.bkacf` | `TARF` | One flagged cut: a TARF clip of about a second around it, with a map holding only that note |

Open one with `?acFile=<URL>` (or a `link` with one of these extensions), the file picker, a dropped file, or the `anticheat` source of the [browser messages](postmessage_protocol.md#anticheat-files). `acMark=<song seconds>` opens a report at a place in the song. A server on another origin has to send CORS headers.

The first two share one layout. All numbers are little endian.

| Part | Bytes | Content |
| --- | --- | --- |
| File header | 8 | Magic, u16 major version (1), u16 minor version |
| Record header | 16 | u8 type, u8 codec (0 stored, 1 raw deflate), u16 reserved, u32 stored length, u32 decoded length, u32 CRC-32 of the decoded payload |
| Record payload | stored length | The payload |

Type 1 is the report or the comparison as UTF-8 JSON, type 2 an embedded [TARF](tarf.md) file; in a comparison the n-th one belongs to the n-th entry of `players`. Other types are skipped. A file may be at most 256 MiB and hold 8 recordings. BeatKhana's developer docs describe the JSON; every field the viewer reads may be missing.

## The Inspect tool

**Cuts** lists every note event with how far the blade passed outside the note's box, or how far it went in. The list filters by flag and saber and sorts by time, distance, angle, speed or distance from the center. Picking a cut stops the scene on the frame it was made on and draws it: the note, the box a good cut has to reach, the blade between the two frames the game tested, and the gap. **Close up** goes there in the flat view.

**Findings** lists a report's findings with their places in the song. **Compare** shows the other recordings beside the play, each with its own color and time offset, and charts how far the saber tips and the head are apart; any of them can be the one that plays.

**View** has what the scene shows:

- Models, dots, or dots with the blades for the sabers and the headset.
- The hitboxes of every note, and the cuts' figures: none, the flagged ones, or all.
- The way of the sabers and the head before and after the current time, with a dot on every recorded frame.
- A flat view (no perspective) from any side. It can follow the head, a saber or the picked cut. Drag to move, drag with the right button or Shift to turn, scroll to zoom. **Depth shown** cuts away what is in front of and behind the middle.

| Key | Action |
| --- | --- |
| Page Down, Page Up | The next or previous flagged cut, or cut of the chosen filter |
| `]`, `[` | The next or previous recorded frame |

## How cuts are measured

The game cuts a note when the box the blade swept between two frames overlaps the note's box. The check does the same with the recorded frames: it finds the frame of the cut from the recorded cut plane, moves the note to where the game had it on that frame, and measures the distance between the swept box and the note's. Chain links, dots, Pro Mode, Strict Angles and Small Notes have boxes or angles of their own, and before game version 1.20 (or with Old Dots) a dot had the box of an arrow. A Pro Mode note is a cube with a second one in front of it, and a fast one leaves more behind it. A chain link's box reaches back towards the link before it.

A cut is flagged from 20 mm outside the box, which leaves room for what the recording rounds off. More is allowed where the recorded cut shows that the note stood somewhere else than the map says, and on chain links, whose place follows from the link before them.

A cut is flagged as against the arrow when its angle is more than 60° off it, or 40° with Strict Angles. That is the angle the game recorded, or the swing's own when the recorded ones are wrong (below).

- When a recording has no player height or a wrong one, all its notes sit too high or too low. The cuts themselves say where the notes were, so they are drawn there and the panel says by how much. **Notes where they were cut** turns that off.
- The recorded angles also tell whether a mod changed how the notes tilt. When that tilt would put many good cuts outside the box and the game's own puts them inside, the angles are wrong, not the cuts. The panel says so and goes by the swings.
- ScoreSaber and TournamentAssistant record the hands, BeatLeader the sabers. Where the two differ, a cut has no matching frame and is listed as **No frame** instead of being measured.
- Maps that move notes with Noodle Extensions are measured where the viewer places the notes.

The check needs a finished recording: it is not available on live streams or in the compositor.
