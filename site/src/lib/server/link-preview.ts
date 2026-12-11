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

// The cards this Worker draws (card.ts), in crates/bsr-card's 512:268 proportions.
export const CARD_PATH = "/preview.png";
export const CARD_WIDTH = 1200;
export const CARD_HEIGHT = 628;

// BeatLeader's cards of a score and a playlist, and the player's own card (its query, if any, names a map or a live
// channel): this Worker draws them all.
const CARD_IMAGE =
  /(<meta (?:property|name)="(?:og:image|twitter:image)" content=")https:\/\/(?:api\.beatleader\.com\/preview\/replay\.png(?=\?scoreId=\d+")|api\.beatleader\.com\/preview\/playlist\.png(?=\?playlist=)|replay\.beatleader\.com\/preview\.png(?=[?"]))/g;

// The preview's links to the player (og:url, twitter:player) name BeatLeader's viewer, and its image is a card:
// they lead back here instead.
export function retarget(html: string, origin: string): string {
  let card = false;
  const retargeted = html
    .replace(
      /(<meta property="(?:og:url|twitter:player)" content=")https:\/\/replay\.beatleader\.com(?=[/?"])/g,
      (_, attribute: string) => attribute + origin,
    )
    .replace(CARD_IMAGE, (_, attribute: string) => {
      card = true;
      return attribute + origin + CARD_PATH;
    });
  if (!card) return retargeted;
  return retargeted
    .replace(
      /(<meta property="og:image:width" content=")\d+/,
      `$1${CARD_WIDTH}`,
    )
    .replace(
      /(<meta property="og:image:height" content=")\d+/,
      `$1${CARD_HEIGHT}`,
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
