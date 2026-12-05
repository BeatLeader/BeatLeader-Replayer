// Inline SVG stand-ins for Font Awesome icons (names follow `fas fa-<name>`). 24-unit grid, drawn with currentColor.

const S = 'fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"';
const F = 'fill="currentColor"';

const PATHS = {
	play: `<path ${F} d="M7 4l13 8-13 8z"/>`,
	pause: `<path ${F} d="M6 4h4v16H6zM14 4h4v16h-4z"/>`,
	expand: `<path ${F} transform="scale(1.2)" d="M7 3H2v5h2V5h3V3zM18 8V3h-5v2h3v3h2zM13 17v-2h3v-3h2v5h-5zM4 12H2v5h5v-2H4v-3z"/>`,
	'step-forward': `<path ${F} d="M5 4l10 8-10 8z"/><path ${S} d="M19 5v14"/>`,
	'step-backward': `<path ${F} d="M19 4L9 12l10 8z"/><path ${S} d="M5 5v14"/>`,
	'forward-fast': `<path ${F} d="M2 5l9 7-9 7zM11 5l9 7-9 7z"/><path ${S} d="M22 5v14"/>`,
	'gauge-simple': `<path ${S} d="M3 17a9 9 0 1 1 18 0"/><path ${S} d="M12 17l5-7"/><circle ${F} cx="12" cy="17" r="2"/>`,
	'volume-up': `<path ${F} d="M3 9h4l6-5v16l-6-5H3z"/><path ${S} d="M16 9a4 4 0 0 1 0 6M18.5 6a8 8 0 0 1 0 12"/>`,
	'volume-down': `<path ${F} d="M3 9h4l6-5v16l-6-5H3z"/><path ${S} d="M16 9a4 4 0 0 1 0 6"/>`,
	'volume-mute': `<path ${F} d="M3 9h4l6-5v16l-6-5H3z"/><path ${S} d="M16 9l6 6M22 9l-6 6"/>`,
	eye: `<path ${S} d="M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12z"/><circle ${F} cx="12" cy="12" r="3"/>`,
	'eye-slash': `<path ${S} d="M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12zM3 3l18 18"/>`,
	bookmark: `<path ${F} d="M6 3h12v18l-6-4.5L6 21z"/>`,
	map: `<path ${S} d="M9 4L3 6v14l6-2 6 2 6-2V4l-6 2-6-2zM9 4v14M15 6v14"/>`,
	robot: `<rect ${S} x="4" y="8" width="16" height="12" rx="2"/><path ${S} d="M12 8V4M9 13v1M15 13v1M9 17h6"/><circle ${F} cx="12" cy="3" r="1.5"/>`,
	repeat: `<path ${S} d="M4 11V9a3 3 0 0 1 3-3h13M17 3l3 3-3 3M20 13v2a3 3 0 0 1-3 3H4M7 21l-3-3 3-3"/>`,
	video: `<rect ${S} x="2" y="6" width="14" height="12" rx="2"/><path ${F} d="M16 10l6-4v12l-6-4z"/>`,
	film: `<rect ${S} x="3" y="3" width="18" height="18" rx="2"/><path ${S} d="M7.5 3v18M16.5 3v18M7.5 12h9M3 7.5h4.5M3 16.5h4.5M16.5 7.5H21M16.5 16.5H21"/>`,
	'arrow-left': `<path ${S} d="M20 12H4M10 6l-6 6 6 6"/>`,
	'arrow-up': `<path ${S} d="M12 20V4M6 10l6-6 6 6"/>`,
	'arrow-right': `<path ${S} d="M4 12h16M14 6l6 6-6 6"/>`,
	keyboard: `<rect ${S} x="2" y="6" width="20" height="12" rx="2"/><path ${S} d="M6 10h0M10 10h0M14 10h0M18 10h0M7 14h10"/>`,
	times: `<path ${S} d="M6 6l12 12M18 6L6 18"/>`,
	xmark: `<path ${S} d="M6 6l12 12M18 6L6 18"/>`,
	'info-circle': `<circle ${S} cx="12" cy="12" r="9"/><path ${S} d="M12 11v6M12 7.5v0"/>`,
	display: `<rect ${S} x="3" y="4" width="18" height="12" rx="1"/><path ${S} d="M9 20h6M12 16v4"/>`,
	'sliders-h': `<path ${S} d="M3 6h18M3 12h18M3 18h18"/><circle ${F} cx="8" cy="6" r="2.5"/><circle ${F} cx="16" cy="12" r="2.5"/><circle ${F} cx="10" cy="18" r="2.5"/>`,
	music: `<path ${S} d="M9 18V5l11-2v13"/><circle ${F} cx="6" cy="18" r="3"/><circle ${F} cx="17" cy="16" r="3"/>`,
	'caret-square-down': `<rect ${S} x="3" y="3" width="18" height="18" rx="2"/><path ${F} d="M8 10h8l-4 5z"/>`,
	clock: `<circle ${S} cx="12" cy="12" r="9"/><path ${S} d="M12 7v5l3 3"/>`,
	home: `<path ${S} d="M3 11l9-8 9 8M5 9v11h5v-6h4v6h5V9"/>`,
	'xmarks-lines': `<path ${S} d="M3 4h18M3 20h18M8 9l6 6M14 9l-6 6"/>`,
	'mountain-city': `<path ${S} d="M2 20l6-10 4 6M10 20V8h5v12M15 20v-8h6v8M2 20h20"/>`,
	palette: `<path ${S} d="M12 3a9 9 0 1 0 0 18c1.5 0 2-1 2-2s-1-2 0-3 3 0 4 0a3 3 0 0 0 3-3c0-5.5-4-10-9-10z"/><circle ${F} cx="7.5" cy="11" r="1.3"/><circle ${F} cx="10" cy="7" r="1.3"/><circle ${F} cx="15" cy="7.5" r="1.3"/>`,
	'wand-sparkles': `<path ${S} d="M4 20L16 8M14 4v3M12.5 5.5h3M19 9v3M17.5 10.5h3M18 2v2M17 3h2"/>`,
	lightbulb: `<path ${S} d="M9 18h6M10 21h4M12 3a6 6 0 0 0-3.5 10.9c.6.5 1 1.2 1 2V16h5v-.1c0-.8.4-1.5 1-2A6 6 0 0 0 12 3z"/>`,
	'lightbulb-slash': `<path ${S} d="M9 18h6M10 21h4M12 3a6 6 0 0 0-3.5 10.9c.6.5 1 1.2 1 2V16h5v-.1c0-.8.4-1.5 1-2A6 6 0 0 0 12 3zM3 3l18 18"/>`,
	'circle-play': `<circle ${S} cx="12" cy="12" r="9"/><path ${F} d="M10 8l6 4-6 4z"/>`,
	'folder-open': `<path ${S} d="M3 19V5h6l2 2h8v3M3 19l3-9h16l-3 9z"/>`,
	'puzzle-piece': `<path ${S} d="M5 8h4a2 2 0 1 1 4 0h4v4a2 2 0 1 1 0 4v4H5v-4a2 2 0 1 0 0-4z"/>`,
	'vr-cardboard': `<path ${S} d="M2 7h20v11h-7l-2-3h-2l-2 3H2z"/><circle ${S} cx="7" cy="12" r="2"/><circle ${S} cx="17" cy="12" r="2"/>`,
	'camera-retro': `<rect ${S} x="2" y="6" width="20" height="14" rx="2"/><path ${S} d="M8 6l2-3h4l2 3"/><circle ${S} cx="12" cy="13" r="4"/>`,
	'rotate-right': `<path ${S} d="M20 12a8 8 0 1 1-3-6.2M20 3v5h-5"/>`,
	'file-export': `<path ${S} d="M14 3H6v18h12V9l-4-6zM14 3v6h4M9 14h6M13 11l3 3-3 3"/>`,
	'file-import': `<path ${S} d="M14 3H6v18h12V9l-4-6zM14 3v6h4M15 14H9M11 11l-3 3 3 3"/>`,
	'list-ul': `<path ${S} d="M9 6h12M9 12h12M9 18h12"/><circle ${F} cx="4" cy="6" r="1.5"/><circle ${F} cx="4" cy="12" r="1.5"/><circle ${F} cx="4" cy="18" r="1.5"/>`,
	'chevron-right': `<path ${S} d="M9 5l7 7-7 7"/>`,
	'forward-step': `<path ${F} d="M5 4l11 8-11 8z"/><path ${S} d="M19 4v16"/>`,
	'backward-step': `<path ${F} d="M19 4L8 12l11 8z"/><path ${S} d="M5 4v16"/>`,
	copy: `<rect ${S} x="8" y="8" width="12" height="12" rx="2"/><path ${S} d="M16 8V5a1 1 0 0 0-1-1H5a1 1 0 0 0-1 1v10a1 1 0 0 0 1 1h3"/>`,
	globe: `<circle ${S} cx="12" cy="12" r="9"/><path ${S} d="M3 12h18M12 3c3 3 3 15 0 18M12 3c-3 3-3 15 0 18"/>`,
	lock: `<rect ${S} x="5" y="11" width="14" height="10" rx="2"/><path ${S} d="M8 11V7a4 4 0 0 1 8 0v4"/>`,
	'square-poll-vertical': `<rect ${S} x="3" y="3" width="18" height="18" rx="2"/><path ${S} d="M8 16v-4M12 16V8M16 16v-6"/>`,
	pen: `<path ${S} d="M4 20l1-5L16 4l4 4L9 19zM14 6l4 4"/>`,
	'trash-can': `<path ${S} d="M4 7h16M10 4h4M6 7l1 13h10l1-13M10 11v6M14 11v6"/>`,
	'grip-vertical': `<circle ${F} cx="9" cy="6" r="1.6"/><circle ${F} cx="15" cy="6" r="1.6"/><circle ${F} cx="9" cy="12" r="1.6"/><circle ${F} cx="15" cy="12" r="1.6"/><circle ${F} cx="9" cy="18" r="1.6"/><circle ${F} cx="15" cy="18" r="1.6"/>`,
	check: `<path ${S} d="M5 12l5 5 9-10"/>`,
	image: `<rect ${S} x="3" y="4" width="18" height="16" rx="2"/><circle ${F} cx="9" cy="10" r="2"/><path ${S} d="M21 17l-5-5-9 8"/>`,
	'user-pen': `<circle ${S} cx="10" cy="8" r="4"/><path ${S} d="M3 21a7 7 0 0 1 10-6.3M14 21l1-3 5-5 2 2-5 5z"/>`,
	'circle-check': `<circle ${F} cx="12" cy="12" r="10"/><path fill="none" stroke="#000" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" d="M7.5 12.5l3 3 6-7"/>`,
	circle: `<circle ${S} cx="12" cy="12" r="9"/>`,
	plus: `<path ${S} d="M12 5v14M5 12h14"/>`,
	bullseye: `<circle ${S} cx="12" cy="12" r="9"/><circle ${S} cx="12" cy="12" r="5"/><circle ${F} cx="12" cy="12" r="1.6"/>`,
	gear: `<path ${S} d="M12 15.5a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7z"/><path ${S} d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z"/>`,
	gamepad: `<path ${S} d="M6 9h4M8 7v4M15 10h.01M18 8h.01"/><path ${S} d="M17.3 5H6.7a4 4 0 0 0-4 3.6L2 15.5A2.6 2.6 0 0 0 6.4 17.6L9 15h6l2.6 2.6a2.6 2.6 0 0 0 4.4-2.1l-.7-6.9A4 4 0 0 0 17.3 5z"/>`,
	cube: `<rect ${S} x="4" y="4" width="16" height="16" rx="3"/><path ${S} d="M8.5 10l3.5 3.5 3.5-3.5"/>`,
	'border-all': `<rect ${S} x="3" y="3" width="18" height="18" rx="2"/><path ${S} d="M3 12h18M12 3v18"/>`,
	maximize: `<path ${S} d="M15 3h6v6M9 21H3v-6M21 3l-7 7M3 21l7-7"/>`,
	minimize: `<path ${S} d="M4 14h6v6M20 10h-6V4M14 10l7-7M3 21l7-7"/>`,
	compress: `<path ${F} transform="scale(1.2)" d="M8 8V3H6v3H2v2h6zM12 8h6V6h-4V3h-2v5zM12 17v-5h6v2h-4v3h-2zM8 12H2v2h4v3h2v-5z"/>`,
	link: `<path ${S} d="M10 13a5 5 0 0 0 7.5.5l3-3a5 5 0 0 0-7-7l-1.7 1.7"/><path ${S} d="M14 11a5 5 0 0 0-7.5-.5l-3 3a5 5 0 0 0 7 7l1.7-1.7"/>`,
	star: `<path ${F} d="M12 2l3 6.5 7 .9-5.2 4.8 1.4 7L12 17.8 5.8 21.2l1.4-7L2 9.4l7-.9z"/>`,
	trophy: `<path ${S} d="M8 21h8M12 17v4M7 4h10v5a5 5 0 0 1-10 0zM7 6H4a3 3 0 0 0 3 4M17 6h3a3 3 0 0 1-3 4"/>`,
	user: `<circle ${S} cx="12" cy="8" r="4"/><path ${S} d="M4 21a8 8 0 0 1 16 0"/>`,
	'up-right': `<path ${S} d="M7 17L17 7M8 7h9v9"/>`,
	bomb: `<circle ${F} cx="10" cy="14" r="7"/><path ${F} d="M13.2 8.4l2.2-2.2 2.4 2.4-2.2 2.2z"/><path ${S} d="M16.6 7.4c.6-1.6 1.6-2.7 3-3.3"/><circle ${F} cx="21" cy="3" r="1.6"/>`,
};

// An empty text node for an unknown name.
export function iconNode(name, cls = '') {
	const tpl = document.createElement('template');
	tpl.innerHTML = icon(name, cls);
	return tpl.content.firstChild || document.createTextNode('');
}

export function icon(name, cls = '') {
	const path = PATHS[name];
	if (!path) return '';
	return `<svg class="icon ${cls}" viewBox="0 0 24 24" aria-hidden="true">${path}</svg>`;
}

// Replaces every <i class="fas fa-<name>"> in `root` with its inline icon, keeping the element's other classes.
export function inlineIcons(root = document) {
	root.querySelectorAll('i[class*="fa-"]').forEach(el => {
		const m = /fa-([a-z-]+)/.exec(el.className);
		if (!m || !PATHS[m[1]]) return;
		const node = iconNode(m[1]);
		const own = [...el.classList].filter(c => !/^(fa[a-z]?|fa-.+)$/.test(c));
		if (own.length) node.classList.add(...own);
		if (el.getAttribute('style')) node.setAttribute('style', el.getAttribute('style'));
		el.replaceWith(node);
	});
}
