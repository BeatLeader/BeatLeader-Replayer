// A crawler unfurling a shared link gets BeatLeader's preview page for the same query (title, image, card type), as
// the BeatLeader viewer's links do.
const PREVIEW_PAGE = "https://api.beatleader.com/preview/prerender/replay";

// Crawler names only: a broader word (Steam, Teams, Line, Discord) is also in some in-app browser's user agent, and
// those people would get a page without the player.
const CRAWLER =
  /Discordbot|Twitterbot|facebookexternalhit|Facebot|Slackbot|TelegramBot|WhatsApp\/|LinkedInBot|Cardyb|Mastodon\/|Pleroma|Akkoma|Misskey|redditbot|Embedly|Iframely|vkShare|SkypeUriPreview|MicrosoftPreview|BingPreview|Googlebot|Google-PageRenderer|bingbot|Applebot|DuckDuckBot|YandexBot|Pinterestbot|Steam HTTP Client|Synapse|ZulipURLPreview|Mattermost-Bot|kakaotalk-scrap|\b(?:bot|crawler|spider)\b/i;

export function isCrawler(userAgent: string): boolean {
  return CRAWLER.test(userAgent);
}

// The preview's links to the player (og:url, twitter:player) name BeatLeader's viewer: they lead back here instead.
export function retarget(html: string, origin: string): string {
  return html.replace(
    /(<meta property="(?:og:url|twitter:player)" content=")https:\/\/replay\.beatleader\.com(?=[/?"])/g,
    (_, attribute: string) => attribute + origin,
  );
}

// null when BeatLeader has no answer: the crawler gets the page itself.
export async function linkPreview(
  url: URL,
  userAgent: string,
  fetcher: typeof fetch = fetch,
): Promise<Response | null> {
  try {
    const response = await fetcher(PREVIEW_PAGE + url.search, {
      headers: { "user-agent": userAgent },
    });
    if (!response.ok) return null;
    return new Response(retarget(await response.text(), url.origin), {
      headers: {
        "content-type": "text/html; charset=utf-8",
        "cache-control": "no-cache",
        vary: "user-agent",
      },
    });
  } catch {
    return null;
  }
}
