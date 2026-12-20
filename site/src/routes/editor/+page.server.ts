import { pageIslands } from "#lib/server/islands.ts";
import type { PageServerLoad } from "./$types";

export const prerender = import.meta.env.BSR_STATIC;
export const csr = false;

export const load: PageServerLoad = pageIslands;
