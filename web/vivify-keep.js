// Whether a map's Vivify content converted for one replay serves another replay of the same map. The conversion reads
// only the replay's game version: from 1.42.1 on the game draws no Vivify TextMeshPro text. Mirrors bsr_vivify::pack.

const TMP_TEXT_FAILS_FROM = [1, 42, 1];

// `version`: "1.40.8_7379"; unknown (a map preview) or not numeric: drawn.
export function textDrawn(version) {
	if (version === null || version === undefined) return true;
	const parts = String(version).split('_')[0].split('.');
	const ver = [0, 0, 0];
	for (let i = 0; i < 3; i++) {
		if (i >= parts.length) break;
		// Rust's u32 parse: digits, an optional leading +, at most 4294967295
		if (!/^\+?\d+$/.test(parts[i])) return true;
		const n = Number(parts[i]);
		if (n > 4294967295) return true;
		ver[i] = n;
	}
	for (let i = 0; i < 3; i++) {
		if (ver[i] !== TMP_TEXT_FAILS_FROM[i]) return ver[i] < TMP_TEXT_FAILS_FROM[i];
	}
	return false;
}

// Whether a converted pack's prefabs hold a TextMeshPro renderer. Layout: magic (8 bytes), version (u32 LE), header
// length (u32 LE), header JSON ({sections: {name: {offset, len}}}), then the sections from the next 16-byte boundary.
// Unreadable: true (converted again rather than kept).
export function packHasText(pack) {
	const bytes = pack instanceof Uint8Array ? pack : new Uint8Array(pack);
	try {
		const len = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength).getUint32(12, true);
		const head = JSON.parse(new TextDecoder().decode(bytes.subarray(16, 16 + len)));
		const blob = head.sections && head.sections.prefabs;
		if (!blob) return false;
		const at = Math.ceil((16 + len) / 16) * 16 + blob.offset;
		if (at + blob.len > bytes.length) return true;
		return new TextDecoder().decode(bytes.subarray(at, at + blob.len)).includes('"kind":"text"');
	} catch (e) {
		return true;
	}
}

// `content`: {textDrawn, hasText} of the conversion.
export function contentFits(content, version) {
	return !!content && (!content.hasText || content.textDrawn === textDrawn(version));
}
