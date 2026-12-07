// The document title and the description meta tags. Their texts for a replay or a map preview are
// crates/bsr-shell-library's cards (the engine package's info_cards).

export const DEFAULT_TITLE = 'Beat Saber web replays';
const DEFAULT_DESCRIPTION = 'Beat Saber replays and map previews in the browser.';

// The title and the description meta tags (og / twitter too); no arguments: the start page's. Link previews come from
// BeatLeader's server, which crawlers get instead of this page.
export function pageMeta(title = DEFAULT_TITLE, description = DEFAULT_DESCRIPTION): void {
	document.title = title;
	const set = (attr: string, key: string, value: string) => {
		let el = document.head.querySelector(`meta[${attr}="${key}"]`);
		if (!el) {
			el = document.createElement('meta');
			el.setAttribute(attr, key);
			document.head.appendChild(el);
		}
		if (el.getAttribute('content') !== value) el.setAttribute('content', value);
	};
	set('name', 'description', description);
	set('property', 'og:title', title);
	set('property', 'og:description', description);
	set('name', 'twitter:title', title);
	set('name', 'twitter:description', description);
}
