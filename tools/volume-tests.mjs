// Tests of the volume model: crates/bsr-shell-core's volume through the boot package as site/src/app/audio/volume.ts reads it
// (a master `volume`; the song at master x `musicMix`, the hit sounds at master x `hitSoundMix`), its keys in
// site/src/app/settings/settings.ts, mute / unmute and the hotkey steps, and a map's _sfxVolume as the hit sounds' part through
// the settings layer.
//   node tools/volume-tests.mjs [modules dir]   (default site/src/app/)
import fs from 'node:fs';
import path from 'node:path';
import {fileURLToPath, pathToFileURL} from 'node:url';
import {bootFrom} from './boot-pkg.mjs';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const WEB = path.resolve(process.argv[2] || path.join(HERE, '..', 'site', 'src', 'app'));
bootFrom(WEB);
let passed = 0;
let failed = 0;
function check(name, ok, detail = '') {
	if (ok) passed++;
	else {
		failed++;
		console.log(`FAIL ${name}${detail ? ': ' + detail : ''}`);
	}
}
const eq = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const near = (a, b) => Math.abs(a - b) < 1e-12;

globalThis.document = {body: {clientWidth: 1200}, getElementById: () => null, querySelectorAll: () => []};
const store = new Map();
globalThis.localStorage = {getItem: k => (store.has(k) ? store.get(k) : null), setItem: (k, v) => store.set(k, String(v))};
globalThis.alert = () => {};
const saved = () => JSON.parse(store.get('settings') || 'null');

const V = await import(pathToFileURL(path.join(WEB, 'audio/volume.ts')).href);
const boot = await import(pathToFileURL(path.join(WEB, 'boot-pkg.ts')).href);
const {Settings, defaults} = await import(pathToFileURL(path.join(WEB, 'settings/settings.ts')).href);
// a map's settings request: crates/bsr-shell-play's mapsettings in the engine package, as site/src/app/settings/map-settings.ts reads it
const engine = await import(pathToFileURL(path.join(WEB, 'pkg', 'bsr_web.js')).href);
engine.initSync({module: fs.readFileSync(path.join(WEB, 'pkg', 'bsr_web_bg.wasm'))});
const mapRequest = (settings, difficulty) => JSON.parse(engine.map_settings_request(JSON.stringify({settings, difficulty})));
const levelsOf = s => V.volumeLevels(boot, k => s.get(k));
// the chrome's M: the boot package's mute over the master (site/src/islands/chrome/playback/volume.svelte.ts)
const toggleMute = (master, mute = new boot.VolumeMute()) => ({master: mute.toggle(master), muted: mute.muted, mute});

{
	const d = defaults();
	check('defaults: master 0.3, music 1, hit sounds 0.5', d.volume === 0.3 && d.musicMix === 1 && d.hitSoundMix === 0.5, JSON.stringify([d.volume, d.musicMix, d.hitSoundMix]));
	check('defaults: no hitSoundVolume', !('hitSoundVolume' in d));
	check('defaults: Simple, no delay', d.volumeMixed === false && d.soundDelay === 0);
	check('the volume keys', eq(V.VOLUME_KEYS, ['volume', 'musicMix', 'hitSoundMix']));
	const l = V.volumeLevels(boot, k => d[k]);
	check('defaults: the song as before (0.3)', l.song === 0.3, String(l.song));
	check('defaults: the hit sounds at 0.15 (were 0.3: the user\'s choice)', near(l.hit, 0.15), String(l.hit));
}

{
	const of = values => V.volumeLevels(boot, k => values[k]);
	const a = of({volume: '0.6', musicMix: '1', hitSoundMix: '0.5'});
	check('master 0.6: song 0.6, hits 0.3', near(a.song, 0.6) && near(a.hit, 0.3));
	const b = of({volume: '0.5', musicMix: '0.4', hitSoundMix: '0.8'});
	check('master 0.5, music 0.4, hits 0.8: song 0.2, hits 0.4', near(b.song, 0.2) && near(b.hit, 0.4) && b.master === 0.5 && b.music === 0.4 && b.hits === 0.8);
	const c = of({volume: '0', musicMix: '1', hitSoundMix: '1'});
	check('master 0: silence, the parts kept', c.song === 0 && c.hit === 0 && c.music === 1 && c.hits === 1);
	const d = of({volume: '1', musicMix: '0', hitSoundMix: '1'});
	check('music 0: the hit sounds alone at the master', d.song === 0 && d.hit === 1);
	const e = of({volume: 1.4, musicMix: -1, hitSoundMix: 'abc'});
	check('clamped: over 1, under 0, not a number = 0', e.master === 1 && e.music === 0 && e.hits === 0 && e.song === 0 && e.hit === 0, JSON.stringify(e));
	const f = of({volume: null, musicMix: undefined, hitSoundMix: '0.25'});
	check('missing values = 0', f.master === 0 && f.music === 0 && f.hits === 0.25 && f.hit === 0);
	check('numbers or range strings alike', eq(of({volume: 0.35, musicMix: 1, hitSoundMix: 0.5}), of({volume: '0.35', musicMix: '1', hitSoundMix: '0.5'})));
}

{
	check('up 0.05', boot.step_volume(0.3, true, false) === 0.35);
	check('down 0.05', boot.step_volume(0.3, false, false) === 0.25);
	check('Shift: 0.025', boot.step_volume(0.3, true, true) === 0.325 && boot.step_volume(0.3, false, true) === 0.275);
	check('a short decimal (0.1 + 0.2 + 0.05)', boot.step_volume(0.1 + 0.2, true, false) === 0.35);
	check('clamped at 1 and 0', boot.step_volume(0.98, true, false) === 1 && boot.step_volume(0.02, false, false) === 0 && boot.step_volume(1, true, true) === 1 && boot.step_volume(0, false, true) === 0);
	check('not a number steps from 0', boot.step_volume(NaN, true, false) === 0.05);
	const m1 = toggleMute(0.45);
	check('mute: master 0, muted', m1.master === 0 && m1.muted === true);
	const m2 = toggleMute(m1.master, m1.mute);
	check('unmute: 0.45 back', m2.master === 0.45 && m2.muted === false);
	const m3 = toggleMute(0);
	check('mute at 0: unmute gives 0', m3.muted && toggleMute(0.7, m3.mute).master === 0);
	check('icon: the master\'s', boot.volume_icon(0) === 'volume-mute' && boot.volume_icon(0.001) === 'volume-mute' && boot.volume_icon(0.2) === 'volume-down' && boot.volume_icon(0.4) === 'volume-up');
	check('labels', boot.volume_label(0.3) === '30%' && boot.volume_label(1) === '100%' && boot.volume_label(0.005) === '1%' && boot.volume_label(-0) === '0%');
	check('stored texts', boot.stored_volume(0.35) === '0.35' && boot.stored_volume(1.4) === '1' && boot.stored_volume(-0) === '0' && boot.stored_volume(NaN) === '0');

	// through the settings, as the chrome writes them (a range's string)
	store.clear();
	const s = new Settings();
	s.set('hitSoundMix', '0.8');
	s.set('volume', '0.6');
	const before = levelsOf(s);
	const m = toggleMute(before.master);
	s.set('volume', boot.stored_volume(m.master));
	const muted = levelsOf(s);
	check('muted: nothing plays, the parts kept', muted.song === 0 && muted.hit === 0 && muted.music === 1 && muted.hits === 0.8);
	const u = toggleMute(muted.master, m.mute);
	s.set('volume', boot.stored_volume(u.master));
	check('unmuted: the levels before', eq(levelsOf(s), before) && near(before.hit, 0.48));
	check('saved: the master and the parts', saved().volume === '0.6' && saved().hitSoundMix === '0.8' && saved().musicMix === 1);
}

// a stored config and an imported file with the old absolute hit level (hitSoundVolume)
{
	store.clear();
	store.set('settings', JSON.stringify({volume: '0.6', hitSoundVolume: '0.8', volumeMixed: true, soundDelay: '0.1', headsetOpacity: 50}));
	const s = new Settings();
	check('stored: the master kept (the song as before)', s.get('volume') === '0.6' && near(levelsOf(s).song, 0.6));
	check('stored: the old hit level dropped', !('hitSoundVolume' in s.settings) && !('hitSoundVolume' in s.user));
	check('stored: the parts at their defaults', s.get('musicMix') === 1 && s.get('hitSoundMix') === 0.5 && near(levelsOf(s).hit, 0.3));
	check('stored: Mixer and the delay kept', s.get('volumeMixed') === true && s.get('soundDelay') === '0.1');
	s.set('headsetOpacity', 60);
	check('the next save: no hitSoundVolume, the new keys', !('hitSoundVolume' in saved()) && saved().musicMix === 1 && saved().hitSoundMix === 0.5 && saved().volume === '0.6');

	store.clear();
	const t = new Settings();
	const fired = [];
	t.onChange((x, key) => fired.push(key));
	t.importText(JSON.stringify({headsetOpacity: 100, reducedDebris: true, volume: '0.2', hitSoundVolume: '0.9'}));
	check('import: the master from the file, the old hit level dropped', t.get('volume') === '0.2' && !('hitSoundVolume' in t.settings) && t.get('hitSoundMix') === 0.5 && near(levelsOf(t).hit, 0.1));
	check('import: the listeners told (key null: the chrome / hitsounds.ts re-read)', fired.includes(null));
	check('import: saved without the old key', !('hitSoundVolume' in saved()) && saved().volume === '0.2');
	t.importText(JSON.stringify({headsetOpacity: 100, reducedDebris: true, volume: '0.4', musicMix: '0.5', hitSoundMix: '0.25'}));
	check('import: a new file\'s parts', near(levelsOf(t).song, 0.2) && near(levelsOf(t).hit, 0.1));
}

// a map's _sfxVolume: the hit sounds' part, held while applied
{
	store.clear();
	const s = new Settings();
	s.set('volume', '0.5');
	s.set('hitSoundMix', '0.8');
	const fired = [];
	s.onChange((x, key) => fired.push(key));
	const req = mapRequest({_playerOptions: {_sfxVolume: 0}}, 'Expert');
	check('the request: the hit sounds\' part 0', eq(req.values, {hitSoundMix: 0}));
	s.setMap(req, true);
	check('applied: the hit sounds silent, the song as it was', levelsOf(s).hit === 0 && near(levelsOf(s).song, 0.5));
	check('applied: hitSoundMix\'s listeners told', eq(fired, ['hitSoundMix']));
	check('applied: the user\'s part stored, not the map\'s', saved().hitSoundMix === '0.8');
	s.set('volume', '0.7');
	check('the master moves under the map: hit sounds still silent', levelsOf(s).hit === 0 && near(levelsOf(s).song, 0.7));
	s.settings.hitSoundMix = '0.3';
	s.sync('hitSoundMix');
	check('a write to the held part: the map\'s stays, the write is the user\'s', s.get('hitSoundMix') === 0 && saved().hitSoundMix === '0.3');
	fired.length = 0;
	s.applyMap(false);
	check('Revert: the user\'s part back', s.get('hitSoundMix') === '0.3' && near(levelsOf(s).hit, 0.21) && eq(fired, ['hitSoundMix']));
	s.applyMap(true);
	check('Apply again: silent', levelsOf(s).hit === 0);
	s.setMap(mapRequest({_playerOptions: {_sfxVolume: 0.6}}, 'Expert'), true);
	check('a map at 0.6: master x 0.6', near(levelsOf(s).hit, 0.42));
	s.setMap(null);
	check('no request: the user\'s', near(levelsOf(s).hit, 0.21));
}

console.log(`${passed} passed, ${failed} failed`);
process.exit(failed ? 1 : 0);
