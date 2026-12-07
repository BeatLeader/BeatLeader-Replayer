// The settings panel's controls its island leaves to the page (site/src/islands/panel: AudioVolume, PhoneSpeed,
// SettingsFile, OpenReplayFiles, OpenInApp): the Audio tab's volume rows and the phone's speed row show the bar's state,
// the buttons run the page's actions. Bound on the server's markup, whose elements the island keeps when it hydrates.
import {VOLUME_KEYS, type VolumeKey} from '../../app/volume.ts';
import type {Speed} from './speed.svelte.ts';
import type {ChromeSettings} from './types.ts';
import type {Volume} from './volume.svelte.ts';

interface PanelActions {
	openFiles(files: File[]): void;
	openInApp(): void;
	// the Simple | Mixer switch changed (the popover's size)
	modeChanged(): void;
}

const LABELS: Record<VolumeKey, string> = {volume: '.volumeMasterLabel', musicMix: '.volumeMusicLabel', hitSoundMix: '.volumeHitsLabel'};

export function bindPanelControls(root: Element, settings: ChromeSettings, speed: Speed, volume: Volume, actions: PanelActions): void {
	const all = <T extends Element>(selector: string) => [...root.querySelectorAll<T>(selector)];
	const byId = <T extends HTMLElement>(id: string) => root.querySelector<T>(`#${id}`)!;

	const speedSliders = all<HTMLInputElement>('.speedSlider');
	const speedLabels = all<HTMLElement>('.songSpeedPercent');
	for (const el of speedSliders) {
		el.addEventListener('input', () => speed.set(el.value));
		el.addEventListener(
			'wheel',
			e => {
				e.preventDefault();
				e.stopPropagation();
				speed.wheel(parseFloat(el.value), e.deltaY < 0, 0.01);
			},
			{passive: false},
		);
	}

	const inputs = (key: string) => all<HTMLInputElement>(`input[data-key="${key}"]`);
	for (const key of VOLUME_KEYS) for (const el of inputs(key)) el.addEventListener('input', () => volume.set(key, parseFloat(el.value)));
	for (const el of inputs('soundDelay')) {
		el.addEventListener('input', () => volume.setDelay(el.value));
		el.addEventListener('dblclick', () => volume.setDelay(0));
	}
	const modeButtons = all<HTMLButtonElement>('.volumeMode button');
	for (const b of modeButtons) {
		b.addEventListener('click', () => {
			volume.setMixed(b.dataset.mixed === 'true');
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
			}
		});
		$effect(() => {
			for (const el of inputs('soundDelay')) el.value = String(volume.delay);
			for (const el of all('.songDelayPercent')) el.textContent = volume.delayLabel;
		});
		$effect(() => {
			for (const b of modeButtons) {
				const on = (b.dataset.mixed === 'true') === volume.mixed;
				b.classList.toggle('active', on);
				b.setAttribute('aria-pressed', String(on));
			}
		});
	});

	byId('exportSettings').addEventListener('click', () => settings.exportFile());
	const picker = byId<HTMLInputElement>('importSettingsPicker');
	byId('importSettings').addEventListener('click', () => picker.click());
	picker.addEventListener('input', () => {
		const file = picker.files?.[0];
		if (file) file.text().then(text => settings.importText(text));
		picker.value = '';
	});
	const file = byId<HTMLInputElement>('file');
	byId('openFiles').addEventListener('click', () => file.click());
	file.addEventListener('change', () => file.files?.length && actions.openFiles([...file.files]));
	byId('openInAppButton').addEventListener('click', () => actions.openInApp());
}
