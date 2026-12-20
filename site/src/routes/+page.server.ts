import { pageIslands } from "#lib/server/islands.ts";
import type { PageServerLoad } from "./$types";

// Rendered per request on Cloudflare, so hooks.server.ts can answer link-preview crawlers; prerendered in a static build.
export const prerender = import.meta.env.BSR_STATIC;
// The page's own scripts (src/app/, bundled apart: vite.client.ts) run it.
export const csr = false;

export const load: PageServerLoad = pageIslands;
