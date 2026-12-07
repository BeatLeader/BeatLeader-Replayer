// The page's own notices over the scene, mounted by src/app/page/: the error box (#error), the load's status lines
// (#loading), the diagnostics line (#hud) and the hidden frame the app link opens in.
import {flushSync, mount} from 'svelte';
import AppLinkFrame from './AppLinkFrame.svelte';
import ErrorBox from './ErrorBox.svelte';
import PageText from './PageText.svelte';

// What #error shows: a message; a crash with Reload (and Play on without Vivify); a map preview's failure with the way
// back to the start page.
export type ErrorContent = {kind: 'message'; text: string} | {kind: 'crash'; heading: string; message: string; reload: () => void; withoutVivify: (() => void) | null} | {kind: 'preview'; text: string; back: () => void};

export class PageView {
	error = $state.raw<ErrorContent | null>(null);
	loading = $state('');
	diagnostics = $state('');
	appFrame: HTMLIFrameElement | undefined;
}

// The error box replaces what the page's head wrote into #error (its start guard).
export function mountErrorBox(host: HTMLElement, view: PageView) {
	host.textContent = '';
	mount(ErrorBox, {target: host, props: {view}});
}

export function mountPageTexts(view: PageView, loading: HTMLElement, hud: HTMLElement) {
	mount(PageText, {target: loading, props: {text: () => view.loading}});
	mount(PageText, {target: hud, props: {text: () => view.diagnostics}});
}

export function mountAppLinkFrame(view: PageView): HTMLIFrameElement {
	mount(AppLinkFrame, {target: document.body, props: {view}});
	flushSync();
	return view.appFrame!;
}
