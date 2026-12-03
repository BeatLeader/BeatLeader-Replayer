// Cloudflare Worker: paths the static assets don't hold are served from the R2 bucket DATA (the game-derived data) with
// GET / HEAD, byte ranges and ETag revalidation. no-cache because a pack must match the wasm of the same deploy.

export default {
	async fetch(request, env) {
		if (request.method !== 'GET' && request.method !== 'HEAD') {
			return new Response('Method not allowed', {status: 405, headers: {Allow: 'GET, HEAD'}});
		}
		let key;
		try {
			key = decodeURIComponent(new URL(request.url).pathname).slice(1);
		} catch (e) {
			return new Response('Bad request', {status: 400});
		}
		if (!key || key.endsWith('/')) return new Response('Not found', {status: 404});

		let object;
		try {
			object =
				request.method === 'HEAD'
					? await env.DATA.head(key)
					: await env.DATA.get(key, {onlyIf: request.headers, range: request.headers});
		} catch (e) {
			// R2 refuses a range outside the object
			return new Response('Range not satisfiable', {status: 416});
		}
		if (object === null) return new Response('Not found', {status: 404});

		const headers = new Headers();
		object.writeHttpMetadata(headers);
		if (!headers.has('Content-Type')) headers.set('Content-Type', 'application/octet-stream');
		headers.set('ETag', object.httpEtag);
		headers.set('Last-Modified', object.uploaded.toUTCString());
		headers.set('Accept-Ranges', 'bytes');
		headers.set('Cache-Control', 'no-cache');

		if (request.method === 'HEAD') {
			headers.set('Content-Length', String(object.size));
			return new Response(null, {headers});
		}
		// a failed precondition: the object comes without its body
		if (!('body' in object)) {
			const revalidation = request.headers.has('If-None-Match') || request.headers.has('If-Modified-Since');
			return new Response(null, {status: revalidation ? 304 : 412, headers});
		}
		if (request.headers.has('Range') && object.range) {
			const {offset, length} = rangeOf(object.range, object.size);
			headers.set('Content-Range', `bytes ${offset}-${offset + length - 1}/${object.size}`);
			return new Response(object.body, {status: 206, headers});
		}
		return new Response(object.body, {headers});
	},
};

// R2Range: {offset, length?} | {offset?, length} | {suffix}
function rangeOf(range, size) {
	if ('suffix' in range) {
		const length = Math.min(range.suffix, size);
		return {offset: size - length, length};
	}
	const offset = range.offset ?? 0;
	return {offset, length: range.length ?? size - offset};
}
