interface HelpSection {
  title: string;
  icon: string;
  hotkeys: [string[], string][];
}

export const HELP_SECTIONS: HelpSection[] = [
  {
    title: "Playback Controls",
    icon: "play",
    hotkeys: [
      [["Space", "K"], "Play / Pause"],
      [
        ["←", "J"],
        "Skip backward (hold Shift for the short step; both steps in Playback settings)",
      ],
      [["→", "L"], "Skip forward (hold Shift for the short step)"],
      [[","], "Previous beat (hold Shift for 0.1 beat)"],
      [["."], "Next beat (hold Shift for 0.1 beat)"],
      [["I"], "Skip intro / outro"],
      [["Shift", "N"], "Next replay in the playlist"],
      [["Shift", "P"], "Previous replay in the playlist"],
      [
        ["Scroll"],
        'Scroll over the scene or the timeline to seek (hold Shift for fine adjust; the scene: "Mouse wheel seeks" in Playback settings)',
      ],
      [
        ["Ctrl", "Scroll"],
        "The browser's zoom (the cameras do not use the wheel)",
      ],
    ],
  },
  {
    title: "Map view",
    icon: "bookmark",
    hotkeys: [
      [
        ["Scroll"],
        "Over the scene: step the song by the first seek box (beats, on its grid)",
      ],
      [["Ctrl", "Scroll"], "Over the scene: step by the second seek box"],
      [["["], "Previous bookmark"],
      [["]"], "Next bookmark"],
    ],
  },
  {
    title: "Speed & Settings",
    icon: "gauge-simple",
    hotkeys: [
      [["+", "="], "Increase playback speed"],
      [["-"], "Decrease playback speed"],
      [["U"], "Toggle auto speed controls"],
      [["O"], "Toggle loop replays"],
    ],
  },
  {
    title: "Audio Controls",
    icon: "volume-up",
    hotkeys: [
      [["↑"], "Increase volume (hold Shift for fine adjust)"],
      [["↓"], "Decrease volume (hold Shift for fine adjust)"],
      [["M"], "Mute / Unmute"],
    ],
  },
  {
    title: "Display Controls",
    icon: "graphics",
    hotkeys: [
      [["F"], "Toggle fullscreen"],
      [["H"], "Show / Hide controls"],
      [["F2"], "Show this help guide"],
    ],
  },
  {
    title: "Camera Controls",
    icon: "video",
    hotkeys: [
      [["Shift", "F"], "Toggle POV / Free camera"],
      [["Shift", "Q"], "Move camera to left view"],
      [["Shift", "R"], "Move camera to center view"],
      [["Shift", "E"], "Move camera to right view"],
      [
        ["W", "A", "S", "D"],
        "Move the free camera (X / C: down / up), drag to look",
      ],
    ],
  },
];
