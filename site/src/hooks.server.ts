import type { Handle } from "@sveltejs/kit/hooks";
import { building } from "$app/env";
import scripts from "virtual:bsr-page-scripts";
import { CARD_PATH, isCrawler, linkPreview } from "#lib/server/link-preview.ts";
import { withScripts } from "#lib/server/page-scripts.ts";

const page = {
  transformPageChunk: ({ html }: { html: string }) =>
    withScripts(html, scripts),
};

export const handle: Handle = async ({ event, resolve }) => {
  // the page's address while it was a file
  if (event.url.pathname === "/index.html") {
    return new Response(null, {
      status: 308,
      headers: { location: "/" + event.url.search },
    });
  }
  if (building) return resolve(event, page);
  if (
    event.url.pathname === CARD_PATH &&
    (event.request.method === "GET" || event.request.method === "HEAD")
  ) {
    // loaded with the first card: the page itself doesn't need the wasm package
    const { previewCard } = await import("#lib/server/card.ts");
    return previewCard(event.url);
  }
  if (event.url.pathname !== "/" && event.url.pathname !== "/editor")
    return resolve(event, page);

  const userAgent = event.request.headers.get("user-agent") ?? "";
  if (event.request.method === "GET" && isCrawler(userAgent)) {
    const preview = await linkPreview(event.url, userAgent);
    if (preview) return preview;
  }

  const response = await resolve(event, page);
  // no-store keeps the page out of browsers' back-forward caches, where a left replay holds its GPU device and memory
  response.headers.set("cache-control", "no-store");
  response.headers.append("vary", "user-agent");
  return response;
};
