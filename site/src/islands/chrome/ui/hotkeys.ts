// The keys' actions are crates/bsr-shell-play's hotkeys; the I key is IntroSkip's (src/app/chrome/extras.ts).
import * as engine from "../../../app/pkg/bsr_web.js";
import type { Ui } from "./ui.svelte.ts";

// KeyboardEvent.keyCode as the hotkeys' keys (Space: its `key`, ' ')
const KEY_NAMES: Record<number, string> = {
  75: "K",
  70: "F",
  39: "ArrowRight",
  76: "L",
  37: "ArrowLeft",
  74: "J",
  190: "Period",
  188: "Comma",
  189: "Minus",
  173: "Minus",
  187: "Equal",
  61: "Equal",
  85: "U",
  79: "O",
  38: "ArrowUp",
  40: "ArrowDown",
  77: "M",
  72: "H",
};

export function listenHotkeys(ui: Ui): void {
  const typing = (event: KeyboardEvent) =>
    event.target instanceof HTMLInputElement && event.target.type === "text";
  const notice = (hotkeyNotice: engine.HotkeyNotice) => {
    ui.notify(hotkeyNotice.text, hotkeyNotice.icon);
    hotkeyNotice.free();
  };
  const { actions, settings, speed, volume, player } = ui;
  document.addEventListener("keydown", (event) => {
    if (typing(event)) return;
    const name = event.key === " " ? "Space" : KEY_NAMES[event.keyCode];
    const action = name
      ? engine.hotkey(name, event.shiftKey, event.ctrlKey)
      : undefined;
    if (!action) return;
    const { kind, forward, fine, needs_load } = action;
    action.free();
    if (needs_load && !actions.loaded()) return;
    switch (kind) {
      case engine.HotkeyKind.TogglePlay:
        if (event.key === " ") event.preventDefault();
        ui.togglePlayback();
        break;
      case engine.HotkeyKind.Fullscreen:
        notice(engine.hotkey_fullscreen_notice(ui.inFullscreen()));
        ui.toggleFullscreen();
        break;
      case engine.HotkeyKind.Seek: {
        if (
          !fine &&
          !actions.playing() &&
          settings.get("arrowSeekMode") === "snap"
        ) {
          if (ui.mapTools?.seekSteps.shown) {
            ui.mapTools.seekSteps.stepBy(
              ui.mapTools.seekSteps.activeSlot,
              forward ? 1 : -1,
            );
          } else {
            const beat = player.time_to_beat(actions.currentTime());
            const step = 0.25;
            const next = forward
              ? Math.floor((beat + 1e-4) / step + 1) * step
              : Math.ceil((beat - 1e-4) / step - 1) * step;
            ui.seek(Math.max(0, player.beat_to_time(Math.max(0, next))));
          }
          break;
        }
        const step = engine.hotkey_seek_step(
          speed.base,
          settings.num(fine ? "skipSecondsShift" : "skipSeconds"),
        );
        ui.seek(
          forward
            ? actions.currentTime() + step
            : Math.max(0, actions.currentTime() - step),
        );
        break;
      }
      case engine.HotkeyKind.Beat:
        // through the map's BPM changes
        ui.seek(
          Math.max(
            0,
            player.beat_to_time(
              player.time_to_beat(actions.currentTime()) +
                engine.hotkey_beat_step(forward, fine),
            ),
          ),
        );
        notice(engine.hotkey_beat_notice(forward, fine));
        break;
      case engine.HotkeyKind.Speed: {
        const next = engine.hotkey_speed(speed.base, forward, fine);
        speed.set(next);
        notice(engine.hotkey_speed_notice(next));
        break;
      }
      case engine.HotkeyKind.SlowMo:
        settings.set("autoSpeedControls", !settings.get("autoSpeedControls"));
        notice(
          engine.hotkey_slow_mo_notice(!!settings.get("autoSpeedControls")),
        );
        break;
      case engine.HotkeyKind.Loop:
        settings.set("loopReplays", !settings.get("loopReplays"));
        notice(engine.hotkey_loop_notice(!!settings.get("loopReplays")));
        break;
      case engine.HotkeyKind.Volume:
        event.preventDefault();
        notice(
          engine.hotkey_volume_notice(volume.step(forward, fine), forward),
        );
        break;
      case engine.HotkeyKind.Mute:
        notice(engine.hotkey_mute_notice(volume.toggleMute()));
        break;
      case engine.HotkeyKind.Controls:
        notice(engine.hotkey_controls_notice(ui.toggleControlsHidden()));
        ui.updateShowControls();
        break;
    }
  });
}
