import assert from "node:assert/strict";
import { test } from "node:test";
import { isCrawler, linkPreview, retarget } from "./link-preview.ts";

const CRAWLERS = [
  "Mozilla/5.0 (compatible; Discordbot/2.0; +https://discordapp.com)",
  "Twitterbot/1.0",
  "facebookexternalhit/1.1 (+http://www.facebook.com/externalhit_uatext.php)",
  "Slackbot-LinkExpanding 1.0 (+https://api.slack.com/robots)",
  "TelegramBot (like TwitterBot)",
  "WhatsApp/2.23.20.0 A",
  "Mozilla/5.0 (compatible; Bluesky Cardyb/1.1; +mailto:support@bsky.app)",
  "http.rb/5.1.1 (Mastodon/4.2.0; +https://mastodon.social/)",
  "Valve/Steam HTTP Client 1.0",
  "Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)",
  "Synapse (bot; +https://github.com/matrix-org/synapse)",
];

const PEOPLE = [
  "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
  "Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Mobile/15E148 Safari/604.1",
  "Mozilla/5.0 (X11; Linux x86_64; rv:133.0) Gecko/20100101 Firefox/133.0",
  "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36 Valve Steam GameOverlay/1718742263",
  "Mozilla/5.0 (Linux; Android 14; CUBOT KINGKONG 9) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36",
  "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36 Telegram-Android/11.5.3",
  "Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile/15E148 Safari Line/14.19.1",
  "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Teams/24295.605.3225.8804 Chrome/126.0.0.0 Safari/537.36",
];

test("crawlers get the preview", () => {
  for (const ua of CRAWLERS) assert.ok(isCrawler(ua), ua);
});

test("browsers, in-app ones too, get the page", () => {
  for (const ua of PEOPLE) assert.ok(!isCrawler(ua), ua);
});

const PREVIEW = `<meta property="og:image:width" content="700">
<meta property="og:image:height" content="400">
<meta property="og:url" content="https://replay.beatleader.com/?scoreId=123">
<meta property="twitter:player" content="https://replay.beatleader.com/?scoreId=123">
<meta property="twitter:image" content="https://api.beatleader.com/preview/replay.png?scoreId=123">
<meta property="og:image" content="https://api.beatleader.com/preview/replay.png?scoreId=123">
<link rel="icon" type="image/png" href="https://replay.beatleader.com/assets/img/favicon-96x96.png">`;

test("the preview links back to this site and shows its card", () => {
  assert.equal(
    retarget(PREVIEW, "https://replayer.beatleader.com"),
    PREVIEW.replaceAll(
      'content="https://replay.beatleader.com/?',
      'content="https://replayer.beatleader.com/?',
    )
      .replaceAll(
        'content="https://api.beatleader.com/preview/replay.png?',
        'content="https://replayer.beatleader.com/preview.png?',
      )
      .replace('content="700"', 'content="1200"')
      .replace('content="400"', 'content="628"'),
  );
  assert.equal(
    retarget(
      '<meta property="og:url" content="https://replay.beatleader.com">',
      "http://127.0.0.1:3020",
    ),
    '<meta property="og:url" content="http://127.0.0.1:3020">',
  );
});

test("playlists, maps, live channels and the player itself get this site's cards", () => {
  const sized = (
    image: string,
  ) => `<meta property="og:image:width" content="700">
<meta property="og:image:height" content="400">
<meta property="twitter:image" content="${image}">
<meta property="og:image" content="${image}">`;
  const cases = [
    [
      "https://api.beatleader.com/preview/playlist.png?playlist=52&amp;scoreId=7",
      "https://replayer.beatleader.com/preview.png?playlist=52&amp;scoreId=7",
    ],
    [
      "https://replay.beatleader.com/preview.png?hash=7ace8eee8e217a00a895aa7d12977cbc9ac0cdc5&amp;difficulty=Expert",
      "https://replayer.beatleader.com/preview.png?hash=7ace8eee8e217a00a895aa7d12977cbc9ac0cdc5&amp;difficulty=Expert",
    ],
    [
      "https://replay.beatleader.com/preview.png?live=76561198059961776",
      "https://replayer.beatleader.com/preview.png?live=76561198059961776",
    ],
    [
      "https://replay.beatleader.com/preview.png",
      "https://replayer.beatleader.com/preview.png",
    ],
  ];
  for (const [theirs, ours] of cases) {
    assert.equal(
      retarget(sized(theirs), "https://replayer.beatleader.com"),
      sized(ours)
        .replace('content="700"', 'content="1200"')
        .replace('content="400"', 'content="628"'),
    );
  }
});

test("other previews keep BeatLeader's image", () => {
  const map = `<meta property="og:image:width" content="700">
<meta property="og:image" content="https://api.beatleader.com/preview/replay.png?id=1a2b3&difficulty=ExpertPlus">`;
  assert.equal(retarget(map, "https://replayer.beatleader.com"), map);
});

test("BeatLeader's preview page for the same query", async () => {
  let asked: [string, string | null] | undefined;
  const fetcher = (async (url: string, init: RequestInit) => {
    asked = [url, new Headers(init.headers).get("user-agent")];
    return new Response(PREVIEW);
  }) as typeof fetch;
  const response = await linkPreview(
    new URL("https://replayer.beatleader.com/?scoreId=123&t=5"),
    "Discordbot/2.0",
    fetcher,
  );
  assert.deepEqual(asked, [
    "https://api.beatleader.com/preview/prerender/replay?scoreId=123&t=5",
    "Discordbot/2.0",
  ]);
  assert.match(
    await response!.text(),
    /content="https:\/\/replayer\.beatleader\.com\/\?scoreId=123"/,
  );
});

test("no preview: the page instead", async () => {
  const failing = (async () =>
    new Response("", { status: 502 })) as typeof fetch;
  assert.equal(
    await linkPreview(
      new URL("https://replayer.beatleader.com/"),
      "Twitterbot/1.0",
      failing,
    ),
    null,
  );
  const offline = (async () => {
    throw new TypeError("fetch failed");
  }) as typeof fetch;
  assert.equal(
    await linkPreview(
      new URL("https://replayer.beatleader.com/"),
      "Twitterbot/1.0",
      offline,
    ),
    null,
  );
});
