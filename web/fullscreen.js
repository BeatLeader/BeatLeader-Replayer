// Which fullscreen a browser offers: the Fullscreen API (iPadOS 16.4+ too), its webkit-prefixed form (iPadOS 12-16.3,
// no promise: a refusal is a webkitfullscreenerror event), or neither: Safari on iPhone (only a <video>'s own
// webkitEnterFullscreen) and frames without fullscreen allowed. There the page hides its own controls instead and, on an
// iPhone, suggests adding it to the Home Screen (a web app without Safari's bars).
// No DOM at evaluation: tests run it in node with stand-in documents.

// {kind: 'api' | 'webkit' | 'page', request(): Promise, exit(): Promise, element(), events: {change, error} names}
export function fullscreenWay(doc, el) {
	const enabled = name => (name in doc ? !!doc[name] : null);
	if (typeof el.requestFullscreen === 'function' && enabled('fullscreenEnabled') !== false) {
		return {
			kind: 'api',
			request: () => el.requestFullscreen(),
			exit: () => (doc.fullscreenElement ? doc.exitFullscreen() : Promise.resolve()),
			element: () => doc.fullscreenElement || null,
			events: {change: 'fullscreenchange', error: 'fullscreenerror'},
		};
	}
	if (typeof el.webkitRequestFullscreen === 'function' && enabled('webkitFullscreenEnabled') !== false) {
		return {
			kind: 'webkit',
			request: () =>
				new Promise((resolve, reject) => {
					const done = ok => () => {
						doc.removeEventListener('webkitfullscreenchange', yes);
						doc.removeEventListener('webkitfullscreenerror', no);
						ok ? resolve() : reject(new Error('fullscreen refused'));
					};
					const yes = done(true);
					const no = done(false);
					doc.addEventListener('webkitfullscreenchange', yes);
					doc.addEventListener('webkitfullscreenerror', no);
					el.webkitRequestFullscreen();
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

// Any browser on an iPhone / iPod (all WebKit) that is not already a Home Screen web app. (An iPad has the Fullscreen API.)
export function homeScreenHint(nav, matchMedia) {
	if (!nav || !/^(iPhone|iPod)/.test(nav.platform || '')) return false;
	const standalone = nav.standalone === true || (typeof matchMedia === 'function' && (matchMedia('(display-mode: standalone)').matches || matchMedia('(display-mode: fullscreen)').matches));
	return !standalone;
}
