// Which fullscreen a browser offers: the Fullscreen API (iPadOS 16.4+ too), its webkit-prefixed form (iPadOS 12-16.3,
// no promise: a refusal is a webkitfullscreenerror event), or neither: Safari on iPhone (only a <video>'s own
// webkitEnterFullscreen) and frames without fullscreen allowed. There the page hides its own controls instead and, on an
// iPhone, suggests adding it to the Home Screen (a web app without Safari's bars).
// No DOM at evaluation: tests run it in node with stand-in documents.

export interface FullscreenWay {
	kind: 'api' | 'webkit' | 'page';
	request(): Promise<void>;
	exit(): Promise<void>;
	element(): Element | null;
	events: {change: string; error: string} | null;
}

interface FullscreenDocument {
	fullscreenEnabled?: boolean;
	fullscreenElement?: Element | null;
	exitFullscreen?(): Promise<void>;
	webkitFullscreenEnabled?: boolean;
	webkitFullscreenElement?: Element | null;
	webkitExitFullscreen?(): void;
	addEventListener(type: string, listener: () => void): void;
	removeEventListener(type: string, listener: () => void): void;
}

interface FullscreenElement {
	requestFullscreen?(): Promise<void>;
	webkitRequestFullscreen?(): void;
}

export function fullscreenWay(doc: FullscreenDocument, el: FullscreenElement): FullscreenWay {
	const enabled = (name: 'fullscreenEnabled' | 'webkitFullscreenEnabled') => (name in doc ? !!doc[name] : null);
	if (typeof el.requestFullscreen === 'function' && enabled('fullscreenEnabled') !== false) {
		return {
			kind: 'api',
			request: () => el.requestFullscreen!(),
			exit: () => (doc.fullscreenElement ? doc.exitFullscreen!() : Promise.resolve()),
			element: () => doc.fullscreenElement || null,
			events: {change: 'fullscreenchange', error: 'fullscreenerror'},
		};
	}
	if (typeof el.webkitRequestFullscreen === 'function' && enabled('webkitFullscreenEnabled') !== false) {
		return {
			kind: 'webkit',
			request: () =>
				new Promise<void>((resolve, reject) => {
					const done = (ok: boolean) => () => {
						doc.removeEventListener('webkitfullscreenchange', yes);
						doc.removeEventListener('webkitfullscreenerror', no);
						if (ok) resolve();
						else reject(new Error('fullscreen refused'));
					};
					const yes = done(true);
					const no = done(false);
					doc.addEventListener('webkitfullscreenchange', yes);
					doc.addEventListener('webkitfullscreenerror', no);
					el.webkitRequestFullscreen!();
				}),
			exit: () => {
				if (doc.webkitFullscreenElement && doc.webkitExitFullscreen) doc.webkitExitFullscreen();
				return Promise.resolve();
			},
			element: () => doc.webkitFullscreenElement || null,
			events: {change: 'webkitfullscreenchange', error: 'webkitfullscreenerror'},
		};
	}
	return {kind: 'page', request: () => Promise.reject(new Error('no fullscreen API')), exit: () => Promise.resolve(), element: () => null, events: null};
}

interface HintNavigator {
	platform?: string;
	standalone?: boolean;
}

// Any browser on an iPhone / iPod (all WebKit) that is not already a Home Screen web app. (An iPad has the Fullscreen API.)
export function homeScreenHint(nav: HintNavigator | null | undefined, matchMedia: ((query: string) => {matches: boolean}) | null): boolean {
	if (!nav || !/^(iPhone|iPod)/.test(nav.platform || '')) return false;
	const standalone = nav.standalone === true || (typeof matchMedia === 'function' && (matchMedia('(display-mode: standalone)').matches || matchMedia('(display-mode: fullscreen)').matches));
	return !standalone;
}
