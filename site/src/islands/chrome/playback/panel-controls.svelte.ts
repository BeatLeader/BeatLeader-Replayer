// The settings panel's controls the page binds on the server's markup (AudioVolume, PhoneSpeed, SettingsFile, ...).
import { VOLUME_KEYS, type VolumeKey } from "../../../app/audio/volume.ts";
import type { Speed } from "./speed.svelte.ts";
import type { ChromeSettings } from "../types.ts";
import type { Volume } from "./volume.svelte.ts";

interface PanelActions {
  openFiles(files: File[]): void;
  openInApp(): void;
  // the Simple | Mixer switch changed (the popover's size)
  modeChanged(): void;
}

const LABELS: Record<VolumeKey, string> = {
  volume: ".volumeMasterLabel",
  musicMix: ".volumeMusicLabel",
  hitSoundMix: ".volumeHitsLabel",
};

function bindTyped(
  el: HTMLInputElement,
  [min, max]: [number, number],
  enter: (value: number) => void,
  shown: () => string,
) {
  el.addEventListener("change", () => {
    const typed = el.valueAsNumber;
    if (Number.isFinite(typed)) enter(Math.min(max, Math.max(min, typed)));
    el.value = shown();
  });
}

export function bindPanelControls(
  root: Element,
  settings: ChromeSettings,
  speed: Speed,
  volume: Volume,
  actions: PanelActions,
): void {
  const all = <T extends Element>(selector: string) => [
    ...root.querySelectorAll<T>(selector),
  ];
  const byId = <T extends HTMLElement>(id: string) =>
    root.querySelector<T>(`#${id}`)!;

  const speedSliders = all<HTMLInputElement>(".speedSlider");
  const speedLabels = all<HTMLElement>(".songSpeedPercent");
  for (const el of speedSliders) {
    el.addEventListener("input", () => speed.set(el.value));
    el.addEventListener(
      "wheel",
      (event) => {
        event.preventDefault();
        event.stopPropagation();
        speed.wheel(parseFloat(el.value), event.deltaY < 0, 0.01);
      },
      { passive: false },
    );
  }

  const inputs = (key: string) =>
    all<HTMLInputElement>(`input[data-key="${key}"]`);
  const typed = (key: string) =>
    all<HTMLInputElement>(`input[data-typed="${key}"]`);
  const percent = (key: VolumeKey) => volume.labels[key].replace(/%$/, "");
  const seconds = () => volume.delayLabel.replace(/s$/, "");
  for (const key of VOLUME_KEYS) {
    for (const el of inputs(key))
      el.addEventListener("input", () => volume.set(key, parseFloat(el.value)));
    for (const el of typed(key))
      bindTyped(
        el,
        [0, 100],
        (value) => volume.set(key, value / 100),
        () => percent(key),
      );
  }
  for (const el of inputs("soundDelay")) {
    el.addEventListener("input", () => volume.setDelay(el.value));
    el.addEventListener("dblclick", () => volume.setDelay(0));
  }
  for (const el of typed("soundDelay"))
    bindTyped(el, [-1, 1], (value) => volume.setDelay(value), seconds);
  const modeButtons = all<HTMLButtonElement>(".volumeMode button");
  for (const button of modeButtons) {
    button.addEventListener("click", () => {
      volume.setMixed(button.dataset.mixed === "true");
      actions.modeChanged();
    });
  }

  $effect.root(() => {
    $effect(() => {
      for (const el of speedSliders) el.value = String(speed.base);
      for (const el of speedLabels) el.textContent = speed.label;
    });
    $effect(() => {
      for (const key of VOLUME_KEYS) {
        for (const el of inputs(key)) el.value = String(volume.values[key]);
        for (const el of all(LABELS[key])) el.textContent = volume.labels[key];
        for (const el of typed(key)) el.value = percent(key);
      }
    });
    $effect(() => {
      for (const el of inputs("soundDelay")) el.value = String(volume.delay);
      for (const el of all(".songDelayPercent"))
        el.textContent = volume.delayLabel;
      for (const el of typed("soundDelay")) el.value = seconds();
    });
    $effect(() => {
      for (const button of modeButtons) {
        const on = (button.dataset.mixed === "true") === volume.mixed;
        button.classList.toggle("active", on);
        button.setAttribute("aria-pressed", String(on));
      }
    });
  });

  byId("exportSettings").addEventListener("click", () => settings.exportFile());
  const picker = byId<HTMLInputElement>("importSettingsPicker");
  byId("importSettings").addEventListener("click", () => picker.click());
  picker.addEventListener("input", () => {
    const file = picker.files?.[0];
    if (file) file.text().then((text) => settings.importText(text));
    picker.value = "";
  });
  const file = byId<HTMLInputElement>("file");
  byId("openFiles").addEventListener("click", () => file.click());
  file.addEventListener(
    "change",
    () => file.files?.length && actions.openFiles([...file.files]),
  );
  byId("openInAppButton").addEventListener("click", () => actions.openInApp());
}
