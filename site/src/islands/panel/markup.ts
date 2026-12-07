// Elements the page's scripts write (a hint's text, a status line, its classes and hidden state): rendered as markup the
// island never enters, so hydration keeps what the scripts wrote before the island was in.

const ESCAPES: Record<string, string> = {'&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;'};

const escape = (text: string) => text.replace(/[&<>"]/g, c => ESCAPES[c]);

export function scriptOwned(tag: string, attributes: Record<string, string | boolean | undefined>, text: string): string {
	const parts = Object.entries(attributes).flatMap(([name, value]) => {
		if (value === undefined || value === false) return [];
		return [value === true ? name : `${name}="${escape(value)}"`];
	});
	return `<${tag}${parts.map(part => ' ' + part).join('')}>${escape(text)}</${tag}>`;
}
