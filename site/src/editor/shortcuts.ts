export interface ShortcutGroup {
  title: string;
  column: 0 | 1;
  items: [string, string][];
}

export const SHORTCUT_GROUPS: ShortcutGroup[] = [
  {
    title: "Playback & Timeline",
    column: 0,
    items: [
      ["Space (tap)", "Play / pause"],
      ["Space (hold)", "Play & return"],
      ["Wheel / ← →", "Step by snap"],
      ["↑ ↓ / PgUp PgDn", "±1 beat / ±4 beats"],
      ["Home", "Jump to start"],
      [", / .", "Prev / next sound"],
      ["+ / -", "Song speed (±10%)"],
      ["Ctrl+Wheel / [ ]", "Snap precision (+Shift ±1)"],
      ["X", "Toggle snap slot"],
      ["Ctrl+Wheel (timeline)", "Timeline zoom"],
      ["B", "Add bookmark"],
      ["Click / Dbl-click (bookmark)", "Jump / edit bookmark"],
    ],
  },
  {
    title: "3D Camera",
    column: 1,
    items: [
      ["Tab", "Quick preview"],
      ["RMB + Drag", "Look"],
      ["RMB + WASD", "Fly"],
      ["RMB + Space / E", "Fly up"],
      ["RMB + Ctrl / Q", "Fly down"],
      ["MMB / Alt+Drag", "Orbit (+Shift pan)"],
      ["Alt + Wheel", "Dolly zoom"],
    ],
  },
  {
    title: "Tools & Objects",
    column: 0,
    items: [
      ["0–7", "Select, Red, Blue, Bomb, Wall, Del, Arc, Chain"],
      ["Shift (hold)", "Select while held"],
      ["Ctrl + Click, Click", "Box select (+Shift add)"],
      ["WASD (pairs)", "Note direction / diagonals"],
      ["Q E Z C", "Diagonals"],
      ["F", "Dot / 45° tilt"],
      ["MMB (note)", "Swap note color"],
      ["Shift + MMB (object)", "Delete object"],
      ["Alt + WASD/F/Wheel", "Rotate note (+Shift: 5° angle)"],
      ["Alt + Shift + Click", "Jump to object's beat"],
      ["Alt + LMB Drag (note)", "Bring to cursor & move"],
      ["Alt + RMB Drag (note)", "Move on grid at its beat"],
      ["Ctrl + Wheel (wall)", "Wall height (+Shift: its bottom)"],
      ["Alt + Wheel (wall)", "Wall length"],
      ["Alt / Shift + Wheel (arc)", "Arc head / tail curve"],
      ["Alt / Shift + Wheel (chain)", "Chain links / squish"],
    ],
  },
  {
    title: "Selection & UI",
    column: 1,
    items: [
      ["Ctrl + Arrows", "Move selection"],
      ["M / Shift+M", "Mirror / swap colors"],
      ["Del / Backspace", "Delete selection"],
      ["Ctrl+A / Esc", "Clear selection / cancel"],
      ["Ctrl+C / Ctrl+V", "Copy / paste (outside: beat list)"],
      ["Ctrl+Z / Ctrl+Y", "Undo / redo"],
      ["Ctrl+S", "Download map"],
      ["F1–F5", "Editor modes"],
      ["T / N", "Timeline / side panel"],
    ],
  },
  {
    title: "Lights",
    column: 1,
    items: [
      ["I / Alt+I", "Add / delete keys"],
      ["J / K", "Previous / next key"],
      ["Shift + ← →", "Move the selection by snap"],
      ["Ctrl+Shift+V", "Paste onto the lane"],
      ["Shift+Wheel", "Scroll the lanes"],
    ],
  },
];
