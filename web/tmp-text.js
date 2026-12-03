// TextMeshPro's layout of a world-space TextMeshPro without wrapping (the flying scores' rich text) for the game's
// "Teko-Medium SDF": TextMeshPro.GenerateTextMesh, TMP_Text.ValidateHtmlTag, DrawUnderlineMesh. Glyph quads (italics
// shear them) in the text's local plane (x right, y up, metres).
// A tag TMP does not accept stays literal text (also <font>, <sprite>, <style>, <gradient>, <material>: the game has no
// such assets for these texts). TMP's missing-character chain (fallback fonts, U+25A1) ends in a space for every
// character the game's fonts lack (U+2022 and the arrows among them).

const FONT_STYLE = {bold: 1, italic: 2, underline: 4, lowercase: 8, uppercase: 16, smallcaps: 32, strikethrough: 64, superscript: 128, subscript: 256, highlight: 512};

const NAMED_COLORS = {
	red: [255, 0, 0, 255],
	lightblue: [173, 216, 230, 255],
	blue: [0, 0, 255, 255],
	grey: [128, 128, 128, 255],
	black: [0, 0, 0, 255],
	green: [0, 255, 0, 255],
	white: [255, 255, 255, 255],
	orange: [255, 128, 0, 255],
	purple: [160, 32, 240, 255],
	yellow: [255, 235, 4, 255],
};

// TMP_Text.HexToInt
function hex(c) {
	const v = parseInt(c, 16);
	return Number.isNaN(v) ? 15 : v;
}

// HexCharsToColor
function hexColor(s) {
	const d = s.slice(1);
	if (d.length === 3 || d.length === 4) {
		const c = [...d].map(x => hex(x) * 16 + hex(x));
		return d.length === 3 ? [...c, 255] : c;
	}
	if (d.length === 6 || d.length === 8) {
		const c = [];
		for (let i = 0; i < d.length; i += 2) c.push(hex(d[i]) * 16 + hex(d[i + 1]));
		return d.length === 6 ? [...c, 255] : c;
	}
	return null;
}

// TMP_Text.ConvertToFloat: sign, digits and one decimal point; other characters are skipped; 32767+ fails
function toFloat(s) {
	if (!s) return null;
	let i = 0;
	let sign = 1;
	if (s[0] === '+') i = 1;
	else if (s[0] === '-') {
		sign = -1;
		i = 1;
	}
	let v = 0;
	let frac = 0;
	let whole = true;
	for (; i < s.length; i++) {
		const c = s.charCodeAt(i);
		if (c === 46) {
			whole = false;
			frac = 0.1;
			continue;
		}
		if (c === 44) break;
		if (c < 48 || c > 57) continue;
		if (whole) v = v * 10 + (c - 48) * sign;
		else {
			v += (c - 48) * frac * sign;
			frac *= 0.1;
		}
	}
	return v > 32767 ? null : v;
}

// ValidateHtmlTag's tokenizer over the text's code points: attrs [{name, value, type ('num' | 'color' | 'string'), unit
// ('px' | 'em' | '%')}], end (a code point index); null when not a tag.
function parseTag(cps, start) {
	let end = -1;
	for (let i = start; i < cps.length && i - start < 128; i++) {
		if (cps[i] === 60) return null;
		if (cps[i] === 62) {
			end = i;
			break;
		}
	}
	if (end < 0) return null;
	// TMP copies each code point into its tag buffer as a (char)
	const body = String.fromCharCode(...cps.slice(start, end));
	const attrs = [];
	let i = 0;
	const parseValue = attr => {
		const c = body[i];
		if (c === '"') {
			const close = body.indexOf('"', i + 1);
			attr.value = body.slice(i + 1, close < 0 ? body.length : close);
			attr.type = 'string';
			i = close < 0 ? body.length : close + 1;
		} else if (c === '#') {
			let j = i;
			while (j < body.length && body[j] !== ' ') j++;
			attr.value = body.slice(i, j);
			attr.type = 'color';
			i = j;
		} else if (c !== undefined && /[0-9+\-.]/.test(c)) {
			let j = i;
			while (j < body.length && !'pe% '.includes(body[j])) j++;
			attr.value = body.slice(i, j);
			attr.type = 'num';
			attr.unit = body[j] === 'e' ? 'em' : body[j] === '%' ? '%' : 'px';
			while (j < body.length && body[j] !== ' ') j++;
			i = j;
		} else {
			let j = i;
			while (j < body.length && body[j] !== ' ') j++;
			attr.value = body.slice(i, j);
			attr.type = 'string';
			i = j;
		}
	};
	let j = 0;
	while (j < body.length && body[j] !== '=' && body[j] !== ' ') j++;
	const first = {name: body.slice(0, j).toLowerCase(), value: null, type: null, unit: 'px'};
	attrs.push(first);
	i = j;
	if (body[i] === '=') {
		i++;
		parseValue(first);
	}
	while (i < body.length) {
		while (body[i] === ' ') i++;
		if (i >= body.length) break;
		let k = i;
		while (k < body.length && body[k] !== '=' && body[k] !== ' ') k++;
		const attr = {name: body.slice(i, k).toLowerCase(), value: null, type: null, unit: 'px'};
		attrs.push(attr);
		i = k;
		if (body[i] === '=') {
			i++;
			parseValue(attr);
		} else if (attrs.length === 2 && first.value === null) {
			// "<name other>": a second bare name is not a tag
			return null;
		}
	}
	return {raw: body, attrs, end};
}

// TMP_FontAsset's face info, styles and glyphs (web/assets/hitscores' font JSON).
export class TmpFont {
	constructor(json) {
		this.json = json;
		this.face = json.face;
		this.glyphs = new Map();
		for (const g of json.glyphs) this.glyphs.set(g[0], {x: g[1], y: g[2], w: g[3], h: g[4], bx: g[5], by: g[6], adv: g[7], scale: g[8]});
		this.padding = json.atlas.padding;
		const m = json.material;
		this.gradientScale = m._GradientScale;
		this.scaleRatioA = m._ScaleRatioA;
		// TMP's SDF shader: weight = lerp(_WeightNormal, _WeightBold, bold) / 4 · _ScaleRatioA · 0.5 (+ _FaceDilate)
		this.weightNormal = (m._WeightNormal / 4 + m._FaceDilate) * m._ScaleRatioA * 0.5;
		this.weightBold = (m._WeightBold / 4 + m._FaceDilate) * m._ScaleRatioA * 0.5;
		this.softness = m._OutlineSoftness * m._ScaleRatioA;
		// GenerateTextMesh's bold style padding (num33)
		this.boldPadding = (json.boldStyle / 4) * m._GradientScale * m._ScaleRatioA;
		this.atlasX = 0;
		this.atlasY = 0;
		this.atlasW = json.atlas.width;
		this.atlasH = json.atlas.height;
		this.underscore = this.glyphs.get(95) || null;
	}

	glyph(code) {
		return this.glyphs.get(code) || null;
	}
}

const isWhite = c => c === 32 || c === 9 || c === 10 || c === 11 || c === 12 || c === 13 || c === 160 || c === 0x2028 || c === 0x2029 || c === 0x1680 || (c >= 0x2000 && c <= 0x200a) || c === 0x202f || c === 0x205f || c === 0x3000;

// o: a TextMeshPro component's fontSize, style (FontStyles bits), characterSpacing, lineSpacing, align, vAlign ('capline' |
// 'middle' | 'top' | 'bottom' | 'baseline'), rect [w, h] (pivot centred), offset (anchoredPosition), richText, parseCtrl.
export function layoutText(text, font, o) {
	const ortho = 0.1;
	const fontSize = o.fontSize;
	const face = font.face;
	const baseStyle = o.style || 0;
	const rectW = o.rect ? o.rect[0] : 0;
	const baseScale = (fontSize / face.pointSize) * face.scale * ortho;
	const num3 = fontSize * 0.01 * ortho;
	const num7 = face.lineHeight - (face.ascentLine - face.descentLine);
	let src = text;
	if (o.parseCtrl) src = src.replace(/\\n/g, '\n').replace(/\\r/g, '\r').replace(/\\t/g, '\t');
	const chars = [];
	for (const ch of src) chars.push(ch.codePointAt(0));

	let style = baseStyle;
	const styleStack = [];
	let sizeStack = [fontSize];
	let currentSize = fontSize;
	let fontScaleMul = 1;
	let baselineOffset = 0;
	const baselineStack = [];
	let colorStack = [null];
	let htmlColor = null; // null: the component's colour
	let htmlAlpha = null;
	const underlineStack = [null];
	let underlineColor = null;
	const strikeStack = [null];
	let strikeColor = null;
	const highlightStack = [];
	let highlight = null;
	let italicAngle = font.json.italicStyle;
	const italicStack = [italicAngle];
	let cSpacing = 0;
	let monoSpacing = 0;
	let duoSpace = false;
	let lineHeight = -32767;
	let lineJust = o.align || 'center';
	const justStack = [lineJust];
	let width = -1;
	let tagIndent = 0;
	const indentStack = [0];
	let tagLineIndent = 0;
	let fxScale = 1;
	let fxRotation = 0;
	let noParse = false;

	let xAdvance = 0;
	let lineOffset = 0;
	let maxLineAscender = -32767;
	let maxLineDescender = 32767;
	let startOfLineAscender = 0;
	let maxCapHeight = 0;
	let lineNumber = 0;
	let firstOfLine = 0;
	const out = [];
	const lines = [];
	let lastNum70 = 0;

	const pad = font.padding;

	const lineEnd = (ci, isLineBreak) => {
		// AdjustLineOffset when this line got taller than its start
		const delta = maxLineAscender - startOfLineAscender;
		if (lineOffset > 0 && Math.abs(delta) > 0.01 && lineHeight === -32767) {
			for (let k = firstOfLine; k <= ci; k++) {
				const c = out[k];
				if (!c) continue;
				for (const p of c.pts) p[1] -= delta;
				c.baseLine -= delta;
				c.ascender -= delta;
				c.descender -= delta;
			}
			lineOffset += delta;
		}
		const asc = maxLineAscender - lineOffset;
		const desc = maxLineDescender - lineOffset;
		let lastVisible = -1;
		for (let k = ci; k >= firstOfLine; k--) {
			if (out[k] && out[k].visible) {
				lastVisible = k;
				break;
			}
		}
		const lastChar = out[lastVisible >= 0 ? lastVisible : ci];
		lines.push({
			first: firstOfLine,
			last: ci,
			maxAdvance: lastChar ? lastChar.xAdvance - lastNum70 : 0,
			ascender: asc,
			descender: desc,
			baseline: -lineOffset,
			alignment: out[firstOfLine] ? out[firstOfLine].alignment : lineJust,
			width: width !== -1 ? Math.min(rectW + 0.0001, width) : rectW + 0.0001,
		});
		if (isLineBreak) {
			lineNumber++;
			firstOfLine = ci + 1;
			const adjusted = out[ci] ? out[ci].adjustedAscender : maxLineAscender;
			if (lineHeight === -32767) lineOffset += -maxLineDescender + adjusted + num7 * baseScale + (o.lineSpacing || 0) * num3;
			else lineOffset += lineHeight + (o.lineSpacing || 0) * num3;
			maxLineAscender = -32767;
			maxLineDescender = 32767;
			startOfLineAscender = adjusted;
			xAdvance = tagLineIndent + tagIndent;
		}
	};

	const tag = t => {
		const a = t.attrs[0];
		const name = a.name;
		const num = () => toFloat(a.value);
		if (noParse) {
			if (name === '/noparse') {
				noParse = false;
				return true;
			}
			return false;
		}
		if (name.startsWith('#')) {
			const c = hexColor(name);
			if (!c || ![4, 5, 7, 9].includes(name.length)) return false;
			htmlColor = c.slice(0, 3);
			htmlAlpha = c[3];
			colorStack.push([htmlColor, htmlAlpha]);
			return true;
		}
		switch (name) {
			case 'b':
				style |= FONT_STYLE.bold;
				styleStack.push(FONT_STYLE.bold);
				return true;
			case '/b':
				if (!(baseStyle & FONT_STYLE.bold) && removeStyle(FONT_STYLE.bold) === 0) style &= ~FONT_STYLE.bold;
				return true;
			case 'i': {
				style |= FONT_STYLE.italic;
				styleStack.push(FONT_STYLE.italic);
				const angle = t.attrs[1] && t.attrs[1].name === 'angle' ? Math.trunc(toFloat(t.attrs[1].value)) : null;
				if (angle !== null && (angle < -180 || angle > 180)) return false;
				italicAngle = angle !== null ? angle : font.json.italicStyle;
				italicStack.push(italicAngle);
				return true;
			}
			case '/i':
				if (!(baseStyle & FONT_STYLE.italic)) {
					if (italicStack.length > 1) italicStack.pop();
					italicAngle = italicStack[italicStack.length - 1];
					if (removeStyle(FONT_STYLE.italic) === 0) style &= ~FONT_STYLE.italic;
				}
				return true;
			case 's':
			case 'u': {
				const bit = name === 's' ? FONT_STYLE.strikethrough : FONT_STYLE.underline;
				style |= bit;
				styleStack.push(bit);
				let c = null;
				const ca = t.attrs[1] && t.attrs[1].name === 'color' ? hexColor(t.attrs[1].value || '') : null;
				if (ca) c = [ca.slice(0, 3), Math.min(htmlAlpha === null ? 255 : htmlAlpha, ca[3])];
				else c = [htmlColor, htmlAlpha];
				if (name === 's') {
					strikeColor = c;
					strikeStack.push(c);
				} else {
					underlineColor = c;
					underlineStack.push(c);
				}
				return true;
			}
			case '/s':
			case '/u': {
				const bit = name === '/s' ? FONT_STYLE.strikethrough : FONT_STYLE.underline;
				if (!(baseStyle & bit) && removeStyle(bit) === 0) style &= ~bit;
				if (name === '/s') {
					if (strikeStack.length > 1) strikeStack.pop();
					strikeColor = strikeStack[strikeStack.length - 1];
				} else {
					if (underlineStack.length > 1) underlineStack.pop();
					underlineColor = underlineStack[underlineStack.length - 1];
				}
				return true;
			}
			case 'mark': {
				style |= FONT_STYLE.highlight;
				styleStack.push(FONT_STYLE.highlight);
				let color = [255, 255, 0, 64];
				let padding = [0, 0, 0, 0];
				for (const at of t.attrs) {
					if (at.name === 'mark' && at.type === 'color') color = hexColor(at.value) || color;
					else if (at.name === 'color') color = hexColor(at.value || '') || [255, 255, 255, 255];
					else if (at.name === 'padding') {
						const p = (at.value || '').split(',').map(v => toFloat(v.trim()));
						if (p.length !== 4 || p.some(v => v === null)) return false;
						padding = p.map(v => v * fontSize * 0.01 * ortho);
					}
				}
				color = [color[0], color[1], color[2], Math.min(htmlAlpha === null ? 255 : htmlAlpha, color[3])];
				highlight = {color, padding};
				highlightStack.push(highlight);
				return true;
			}
			case '/mark':
				if (!(baseStyle & FONT_STYLE.highlight)) {
					highlightStack.pop();
					highlight = highlightStack.length ? highlightStack[highlightStack.length - 1] : null;
					if (removeStyle(FONT_STYLE.highlight) === 0) style &= ~FONT_STYLE.highlight;
				}
				return true;
			case 'sub':
			case 'sup': {
				const sizeKey = name === 'sub' ? 'subscriptSize' : 'superscriptSize';
				const offKey = name === 'sub' ? 'subscriptOffset' : 'superscriptOffset';
				fontScaleMul *= face[sizeKey] > 0 ? face[sizeKey] : 1;
				baselineStack.push(baselineOffset);
				const s4 = (currentSize / face.pointSize) * face.scale * ortho;
				baselineOffset += face[offKey] * s4 * fontScaleMul;
				const bit = name === 'sub' ? FONT_STYLE.subscript : FONT_STYLE.superscript;
				styleStack.push(bit);
				style |= bit;
				return true;
			}
			case '/sub':
			case '/sup': {
				const bit = name === '/sub' ? FONT_STYLE.subscript : FONT_STYLE.superscript;
				const sizeKey = name === '/sub' ? 'subscriptSize' : 'superscriptSize';
				if (style & bit) {
					if (fontScaleMul < 1) {
						baselineOffset = baselineStack.pop() || 0;
						fontScaleMul /= face[sizeKey] > 0 ? face[sizeKey] : 1;
					}
					if (removeStyle(bit) === 0) style &= ~bit;
				}
				return true;
			}
			case 'font-weight':
				return num() !== null;
			case '/font-weight':
				return true;
			case 'pos': {
				const v = num();
				if (v === null) return false;
				if (a.unit === 'px') xAdvance = v * ortho;
				else if (a.unit === 'em') xAdvance = v * currentSize * ortho;
				else xAdvance = (rectW * v) / 100;
				return true;
			}
			case '/pos':
				return true;
			case 'voffset': {
				const v = num();
				if (v === null || a.unit === '%') return false;
				baselineOffset = a.unit === 'em' ? v * ortho * currentSize : v * ortho;
				return true;
			}
			case '/voffset':
				baselineOffset = 0;
				return true;
			case 'page':
			case 'nobr':
			case '/nobr':
				return true;
			case 'size': {
				const v = num();
				if (v === null) return false;
				if (a.unit === 'px') {
					if (a.value[0] === '+' || a.value[0] === '-') currentSize = fontSize + v;
					else currentSize = v;
				} else if (a.unit === 'em') currentSize = fontSize * v;
				else currentSize = (fontSize * v) / 100;
				sizeStack.push(currentSize);
				return true;
			}
			case '/size':
				if (sizeStack.length > 1) sizeStack.pop();
				currentSize = sizeStack[sizeStack.length - 1];
				return true;
			case 'space': {
				const v = num();
				if (v === null || a.unit === '%') return false;
				xAdvance += a.unit === 'em' ? v * ortho * currentSize : v * ortho;
				return true;
			}
			case 'alpha': {
				if (!a.value || a.value.length !== 3) return false;
				htmlAlpha = hex(a.value[1]) * 16 + hex(a.value[2]);
				return true;
			}
			case 'a':
			case '/a':
			case 'link':
			case '/link':
			case 'action':
			case '/action':
				return true;
			case 'align': {
				const v = (a.value || '').toLowerCase();
				if (!['left', 'right', 'center', 'justified', 'flush'].includes(v)) return false;
				lineJust = v;
				justStack.push(v);
				return true;
			}
			case '/align':
				if (justStack.length > 1) justStack.pop();
				lineJust = justStack[justStack.length - 1];
				return true;
			case 'width': {
				const v = num();
				if (v === null || a.unit === 'em') return false;
				width = a.unit === 'px' ? v * ortho : (rectW * v) / 100;
				return true;
			}
			case '/width':
				width = -1;
				return true;
			case 'color': {
				if (a.type === 'color') {
					const c = hexColor(a.value);
					if (!c || ![4, 5, 7, 9].includes(a.value.length)) return false;
					htmlColor = c.slice(0, 3);
					htmlAlpha = c[3];
				} else {
					const c = NAMED_COLORS[(a.value || '').toLowerCase()];
					if (!c) return false;
					htmlColor = c.slice(0, 3);
					htmlAlpha = c[3];
				}
				colorStack.push([htmlColor, htmlAlpha]);
				return true;
			}
			case '/color':
				if (colorStack.length > 1) colorStack.pop();
				[htmlColor, htmlAlpha] = colorStack[colorStack.length - 1] || [null, null];
				return true;
			case 'cspace': {
				const v = num();
				if (v === null || a.unit === '%') return false;
				cSpacing = a.unit === 'em' ? v * ortho * currentSize : v * ortho;
				return true;
			}
			case '/cspace':
				if (out.length) {
					xAdvance -= cSpacing;
					out[out.length - 1].xAdvance = xAdvance;
				}
				cSpacing = 0;
				return true;
			case 'mspace': {
				const v = num();
				if (v === null || a.unit === '%') return false;
				monoSpacing = a.unit === 'em' ? v * ortho * currentSize : v * ortho;
				if (t.attrs[1] && t.attrs[1].name === 'duospace') duoSpace = toFloat(t.attrs[1].value) !== 0;
				return true;
			}
			case '/mspace':
				monoSpacing = 0;
				duoSpace = false;
				return true;
			case 'indent': {
				const v = num();
				if (v === null) return false;
				tagIndent = a.unit === 'px' ? v * ortho : a.unit === 'em' ? v * ortho * currentSize : (rectW * v) / 100;
				indentStack.push(tagIndent);
				xAdvance = tagIndent;
				return true;
			}
			case '/indent':
				if (indentStack.length > 1) indentStack.pop();
				tagIndent = indentStack[indentStack.length - 1];
				return true;
			case 'line-indent': {
				const v = num();
				if (v === null) return false;
				tagLineIndent = a.unit === 'px' ? v * ortho : a.unit === 'em' ? v * ortho * currentSize : (rectW * v) / 100;
				xAdvance += tagLineIndent;
				return true;
			}
			case '/line-indent':
				tagLineIndent = 0;
				return true;
			case 'lowercase':
			case 'uppercase':
			case 'allcaps':
			case 'smallcaps': {
				const bit = name === 'lowercase' ? FONT_STYLE.lowercase : name === 'smallcaps' ? FONT_STYLE.smallcaps : FONT_STYLE.uppercase;
				style |= bit;
				styleStack.push(bit);
				return true;
			}
			case '/lowercase':
			case '/uppercase':
			case '/allcaps':
			case '/smallcaps': {
				const bit = name === '/lowercase' ? FONT_STYLE.lowercase : name === '/smallcaps' ? FONT_STYLE.smallcaps : FONT_STYLE.uppercase;
				if (!(baseStyle & bit) && removeStyle(bit) === 0) style &= ~bit;
				return true;
			}
			case 'line-height': {
				const v = num();
				if (v === null) return false;
				if (a.unit === 'px') lineHeight = v * ortho;
				else if (a.unit === 'em') lineHeight = v * ortho * currentSize;
				else lineHeight = (face.lineHeight * v) / 100 * ((currentSize / face.pointSize) * face.scale * ortho);
				return true;
			}
			case '/line-height':
				lineHeight = -32767;
				return true;
			case 'noparse':
				noParse = true;
				return true;
			case 'scale': {
				const v = num();
				if (v === null) return false;
				fxScale = v;
				return true;
			}
			case '/scale':
				fxScale = 1;
				return true;
			case 'rotate': {
				const v = num();
				if (v === null) return false;
				fxRotation = v;
				return true;
			}
			case '/rotate':
				fxRotation = 0;
				return true;
			case 'margin':
			case '/margin':
			case 'margin-left':
			case 'margin-right':
				// accepted, without its effect on the line widths
				return a.type !== null || name === '/margin';
			default:
				return false;
		}
	};
	// TMP_TextProcessingStack<FontStyles>.Remove: how many of the style stay pushed
	const removeStyle = bit => {
		const i = styleStack.lastIndexOf(bit);
		if (i >= 0) styleStack.splice(i, 1);
		return styleStack.filter(b => b === bit).length;
	};

	for (let i = 0; i < chars.length; i++) {
		let code = chars[i];
		if (code === 26) continue;
		if (o.richText && code === 60) {
			const t = parseTag(chars, i + 1);
			if (t) {
				if (t.attrs[0].name === 'br' && !noParse) {
					code = 10;
					i = t.end;
				} else if (tag(t)) {
					i = t.end;
					continue;
				}
			}
		}
		let small = 1;
		const ch = String.fromCodePoint(code);
		if (style & FONT_STYLE.uppercase) code = ch.toUpperCase().codePointAt(0);
		else if (style & FONT_STYLE.lowercase) code = ch.toLowerCase().codePointAt(0);
		else if (style & FONT_STYLE.smallcaps && ch !== ch.toUpperCase()) {
			small = 0.8;
			code = ch.toUpperCase().codePointAt(0);
		}
		// TMP's missing-character chain ends in a space
		let g = code === 10 || code === 13 ? font.glyph(32) : font.glyph(code);
		let shown = code;
		if (!g) {
			g = font.glyph(32);
			shown = 32;
		}
		const elemScale = (currentSize * small) / face.pointSize * face.scale * ortho;
		const scale = elemScale * fontScaleMul * g.scale;
		const asc = face.ascentLine;
		const desc = face.descentLine;
		const white = isWhite(shown);
		const bold = (style & FONT_STYLE.bold) !== 0;
		const num24 = o.characterSpacing || 0;
		let num31 = 0;
		if (monoSpacing !== 0) {
			num31 = (duoSpace && (shown === 46 || shown === 58 || shown === 44) ? monoSpacing / 4 : monoSpacing / 2) - (g.w / 2 + g.bx) * scale;
			xAdvance += num31;
		}
		const num33 = bold ? font.boldPadding : (font.json.normalStyle / 4) * font.gradientScale * font.scaleRatioA;
		const num34 = bold ? font.json.boldSpacing : 0;
		const num15 = face.baseline * elemScale * fontScaleMul * face.scale;
		// quad TL, BL, TR, BR
		const tlx = xAdvance + (g.bx * fxScale - pad - num33) * scale;
		const tly = num15 + (g.by + pad) * scale - lineOffset + baselineOffset;
		const bly = tly - (g.h + pad * 2) * scale;
		const trx = tlx + (g.w * fxScale + pad * 2 + num33 * 2) * scale;
		const pts = [
			[tlx, tly],
			[tlx, bly],
			[trx, tly],
			[trx, bly],
		];
		if (style & FONT_STYLE.italic) {
			const shear = italicAngle * 0.01;
			const num37 = ((face.capLine - (face.baseline + baselineOffset)) / 2) * fontScaleMul * face.scale;
			const top = shear * ((g.by + pad + num33 - num37) * scale);
			const bottom = shear * ((g.by - g.h - pad - num33 - num37) * scale);
			pts[0][0] += top;
			pts[2][0] += top;
			pts[1][0] += bottom;
			pts[3][0] += bottom;
		}
		if (fxRotation !== 0) {
			const cx = (pts[2][0] + pts[1][0]) / 2;
			const cy = (pts[2][1] + pts[1][1]) / 2;
			const r = (fxRotation * Math.PI) / 180;
			const [cs, sn] = [Math.cos(r), Math.sin(r)];
			for (const p of pts) {
				const x = p[0] - cx;
				const y = p[1] - cy;
				p[0] = cx + x * cs - y * sn;
				p[1] = cy + x * sn + y * cs;
			}
		}
		const num38 = (asc * scale) / small + baselineOffset;
		const num39 = (desc * scale) / small + baselineOffset;
		let num40 = num38;
		let num41 = num39;
		const firstInLine = out.length === firstOfLine;
		const c = {
			code: shown,
			visible: !white && shown !== 173 && shown !== 3,
			pts,
			g,
			bold,
			scale,
			pointSize: currentSize,
			color: htmlColor,
			alpha: htmlAlpha,
			underline: style & FONT_STYLE.underline ? underlineColor : null,
			strike: style & FONT_STYLE.strikethrough ? strikeColor : null,
			highlight: style & FONT_STYLE.highlight ? highlight : null,
			baseLine: num15 - lineOffset + baselineOffset,
			alignment: lineJust,
			lineNumber,
			xAdvance: 0,
			ascender: 0,
			descender: 0,
			adjustedAscender: 0,
		};
		if (firstInLine || !white) {
			if (baselineOffset !== 0) {
				num40 = Math.max((num38 - baselineOffset) / fontScaleMul, num40);
				num41 = Math.min((num39 - baselineOffset) / fontScaleMul, num41);
			}
			maxLineAscender = Math.max(num40, maxLineAscender);
			maxLineDescender = Math.min(num41, maxLineDescender);
			c.adjustedAscender = num40;
			c.ascender = num38 - lineOffset;
			c.descender = num39 - lineOffset;
		} else {
			c.adjustedAscender = maxLineAscender;
			c.ascender = maxLineAscender - lineOffset;
			c.descender = maxLineDescender - lineOffset;
		}
		if (lineNumber === 0 && (firstInLine || !white)) maxCapHeight = Math.max(maxCapHeight, (face.capLine * scale) / small);
		if (code === 9) {
			const tab = face.tabWidth * font.json.tabSize * scale;
			const next = Math.ceil(xAdvance / tab) * tab;
			xAdvance = next > xAdvance ? next : xAdvance + tab;
		} else if (monoSpacing !== 0) {
			const num66 = duoSpace && (shown === 46 || shown === 58 || shown === 44) ? monoSpacing / 2 - num31 : monoSpacing - num31;
			xAdvance += num66 + (font.json.normalSpacingOffset + num24) * num3 + cSpacing;
		} else {
			xAdvance += g.adv * fxScale * scale + (font.json.normalSpacingOffset + num24 + num34) * num3 + cSpacing;
		}
		c.xAdvance = xAdvance;
		lastNum70 = (font.json.normalSpacingOffset + num24 + num34) * num3 + cSpacing;
		if (code === 13) xAdvance = tagIndent;
		out.push(c);
		const ci = out.length - 1;
		if (code === 10 || code === 11 || code === 0x2028 || code === 0x2029) lineEnd(ci, true);
		else if (i === chars.length - 1) lineEnd(ci, false);
	}
	if (!out.length) return {glyphs: [], quads: [], extents: null};
	if (lines.length === 0 || lines[lines.length - 1].last !== out.length - 1) lineEnd(out.length - 1, false);

	// alignment within the rect (pivot centred)
	const [rw, rh] = o.rect || [0, 0];
	const left = -rw / 2 + (o.offset ? o.offset[0] : 0);
	const cy = o.offset ? o.offset[1] : 0;
	let vy = 0;
	switch (o.vAlign || 'capline') {
		case 'top':
			vy = cy + rh / 2 - lines[0].ascender;
			break;
		case 'bottom':
			vy = cy - rh / 2 - lines[lines.length - 1].descender;
			break;
		case 'middle':
			vy = cy - (lines[0].ascender + lines[lines.length - 1].descender) / 2;
			break;
		case 'baseline':
			vy = cy;
			break;
		default:
			vy = cy - maxCapHeight / 2;
	}
	for (const line of lines) {
		let x = left;
		const w = line.width;
		switch (line.alignment) {
			case 'center':
				x += w / 2 - line.maxAdvance / 2;
				break;
			case 'right':
				x += w - line.maxAdvance;
				break;
			default:
				break;
		}
		line.dx = x;
		line.dy = vy;
		for (let k = line.first; k <= line.last; k++) {
			const c = out[k];
			for (const p of c.pts) {
				p[0] += x;
				p[1] += vy;
			}
			c.baseLine += vy;
			c.ascender += vy;
			c.descender += vy;
		}
	}
	return {glyphs: out, lines, font, extras: decorations(out, lines, font)};
}

// Underlines and strikethroughs (DrawUnderlineMesh with the underscore glyph: its left half, a sliver of its middle
// stretched, its right half) and highlights (a solid quad behind the characters), per run of characters.
function decorations(out, lines, font) {
	const res = [];
	const u = font.underscore;
	const face = font.face;
	const runs = (key, same) => {
		for (const line of lines) {
			let run = null;
			for (let k = line.first; k <= line.last; k++) {
				const c = out[k];
				const on = c[key] && !(c.code === 10 || c.code === 11 || c.code === 13);
				if (on && run && !same(run, c)) {
					res.push({kind: key, run});
					run = null;
				}
				if (on) {
					if (!run) run = {first: c, last: c, chars: [c]};
					else {
						run.last = c;
						run.chars.push(c);
					}
				} else if (run) {
					res.push({kind: key, run});
					run = null;
				}
			}
			if (run) res.push({kind: key, run});
		}
	};
	runs('underline', (r, c) => r.first.underline === c.underline);
	runs('strike', (r, c) => r.first.strike === c.strike && r.first.pointSize === c.pointSize && Math.abs(r.first.baseLine - c.baseLine) < 1e-6);
	runs('highlight', (r, c) => r.first.highlight === c.highlight);
	const quads = [];
	for (const {kind, run} of res) {
		const vis = run.chars.filter(c => c.visible);
		if (!vis.length) continue;
		const first = vis[0];
		const last = vis[vis.length - 1];
		const x0 = Math.min(first.pts[0][0], first.pts[1][0]) + (first.g.bx >= 0 ? 0 : 0);
		const x1 = Math.max(last.pts[2][0], last.pts[3][0]);
		if (kind === 'highlight') {
			const h = first.highlight;
			const top = Math.max(...vis.map(c => c.ascender)) + h.padding[2];
			const bottom = Math.min(...vis.map(c => c.descender)) - h.padding[3];
			quads.push({type: 'solid', x0: x0 - h.padding[0], x1: x1 + h.padding[1], y0: bottom, y1: top, color: h.color.slice(0, 3), alpha: h.color[3]});
			continue;
		}
		if (!u) continue;
		const maxScale = Math.max(...vis.map(c => c.scale));
		const y =
			kind === 'underline'
				? Math.min(...vis.map(c => c.baseLine + face.underlineOffset * maxScale))
				: first.baseLine + face.strikethroughOffset * first.scale;
		const s = kind === 'underline' ? maxScale : first.scale;
		const thick = face.underlineThickness;
		const pad = font.padding;
		const color = kind === 'underline' ? first.underline : first.strike;
		const half = Math.min((u.w / 2) * s, (x1 - x0) / 2);
		const yb = y - (thick + pad) * s;
		const yt = y + pad * s;
		const ps = pad * (kind === 'underline' ? first.scale / s : 1);
		const pe = pad * (kind === 'underline' ? last.scale / s : 1);
		// atlas texels (top-left origin): the underscore's rect with the padding
		const vt = u.y - pad;
		const vb = u.y + u.h + pad;
		const mid = u.x + u.w / 2;
		quads.push({type: 'sdf', x0, x1: x0 + half, yt, yb, u0: u.x - ps, u1: mid, vt, vb, color: color ? color[0] : null, alpha: color ? color[1] : null});
		quads.push({type: 'sdf', x0: x0 + half, x1: x1 - half, yt, yb, u0: mid - mid * 0.001, u1: mid + mid * 0.001, vt, vb, color: color ? color[0] : null, alpha: color ? color[1] : null});
		quads.push({type: 'sdf', x0: x1 - half, x1, yt, yb, u0: mid, u1: u.x + u.w + pe, vt, vb, color: color ? color[0] : null, alpha: color ? color[1] : null});
	}
	return quads;
}

// {pts: [TL, BL, TR, BR], uv: atlas texels (top-left origin), bold, color (rgb 0..255, null: the component's), alpha,
// solid}: highlights first (TMP draws them under the text), then underlines / strikethroughs, then the glyphs.
export function textQuads(layout) {
	const res = [];
	const font = layout.font;
	if (!layout.glyphs) return res;
	for (const d of layout.extras || []) {
		if (d.type === 'solid') res.unshift({pts: [[d.x0, d.y1], [d.x0, d.y0], [d.x1, d.y1], [d.x1, d.y0]], solid: true, color: d.color, alpha: d.alpha});
		else res.push({pts: [[d.x0, d.yt], [d.x0, d.yb], [d.x1, d.yt], [d.x1, d.yb]], uv: [d.u0, d.vt, d.u1, d.vb], bold: false, color: d.color, alpha: d.alpha});
	}
	for (const c of layout.glyphs) {
		if (!c.visible) continue;
		const g = c.g;
		const extra = font.padding + (c.bold ? font.boldPadding : 0);
		res.push({pts: c.pts, uv: [g.x - extra, g.y - extra, g.x + g.w + extra, g.y + g.h + extra], bold: c.bold, color: c.color, alpha: c.alpha});
	}
	return res;
}
