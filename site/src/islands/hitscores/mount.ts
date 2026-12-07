import {mount} from 'svelte';
import type {IconPaths} from '#lib/icons.ts';
import type {HitScoreConfigs} from '../../app/hit-score-configs.svelte.ts';
import HsvActive from './HsvActive.svelte';
import HsvConfigList from './HsvConfigList.svelte';
import HsvEditorHost from './HsvEditorHost.svelte';
import HsvMessage from './HsvMessage.svelte';
import HsvServer from './HsvServer.svelte';

// The Hit scores tab's parts, in the places the settings panel's markup leaves them (its island hydrates around them):
// the configs' list and buttons, the line on what plays, the messages, the BeatLeader configs and the editor.
export function mountHitScores(configs: HitScoreConfigs, icons: IconPaths) {
	const at = (id: string) => document.getElementById(id)!;
	mount(HsvConfigList, {target: at('hsvConfigs'), props: {configs, icons}});
	mount(HsvActive, {target: at('hsvActive'), props: {configs}});
	mount(HsvMessage, {target: at('hsvMessage'), props: {configs}});
	mount(HsvServer, {target: at('hsvServer'), props: {configs, icons}});
	const host = at('hsvEditor');
	mount(HsvEditorHost, {target: host, props: {configs, icons, host}});
}
