# BeatLeader profile colors + HitScoreVisualizer configs: the server contract

From the beatleader-server session (2026-11-11), relayed by the coordinator.

**Status:** the server code is written but uncommitted, not built, not migrated and not deployed. The user still has to
build it, add the EF migration (7 color columns + `HsvConfigId` on ProfileSettings, a new `HsvConfigs` table) and
deploy. Until the deploy, the new routes answer 404 and `PATCH /user` ignores the new parameters.

## CORS
No change needed. Credentialed preflights (`OPTIONS` for PATCH / POST / PUT / DELETE with
`Access-Control-Request-Headers: content-type`) from https://replay.beatleader.com and https://replayx.beatleader.com
were checked on prod. Every one answered 204 with the exact origin and `Access-Control-Allow-Credentials: true`, on any
route.

## 1. The color scheme
`PATCH /user?<key>=%23rrggbb` (with credentials). Rules:
- Send any subset of the keys; each key is independent.
- `#rrggbb` or `#rrggbbaa` sets a color; an empty value (`<key>=`) clears it to null. Unsent keys are never touched.
- Validation: `#` plus exactly 6 or 8 hex digits. All zeros (`#000000` / `#00000000`) is rejected, and `#` is now
  required for the sabers too.
- Errors: an invalid key → 400 with the plain-text body `<key> is not valid`, and nothing from that request is applied.
- Success → 200 with an empty body.

| Key (= the `profileSettings` JSON key) | Meaning |
|---|---|
| `leftSaberColor` | saber A (existing) |
| `rightSaberColor` | saber B (existing) |
| `environmentColor0` | red lights |
| `environmentColor1` | blue lights |
| `environmentColorW` | white |
| `environmentColor0Boost` | red lights, boosted |
| `environmentColor1Boost` | blue lights, boosted |
| `environmentColorWBoost` | white, boosted |
| `obstaclesColor` | walls |

Reading:
- The colors are in `player.profileSettings`, both on `GET /user` and on every public player object (`/player/{id}`,
  a score's player, ...).
- The 7 new keys and `hsvConfigId` are left out of the JSON when unset: a missing key means null.
- `leftSaberColor` / `rightSaberColor` are always present (null when unset).

Role gating is applied at read time:
- If the player's role contains none of tipper, supporter, sponsor, creator, rankedteam, qualityteam, juniorrankedteam
  or admin, all 9 colors and `hsvConfigId` are stripped from every response, including the owner's own `GET /user`.
- Writes are not gated.
- The JS player's client role list missed creator and juniorrankedteam; the real strings are "rankedteam" and
  "qualityteam".

## 2. HitScoreVisualizer configs

Limits:
- The config is a JSON object of at most 64 KB (UTF-8), measured after the server compacts it: whitespace is removed;
  key order and values are kept. No comments: send `JSON.stringify` output.
- The request body is at most 256 KB.
- The name is 1-64 characters after trimming.
- At most 20 configs per player.

Errors: 400 bodies are plain text. A banned player gets 400 "You are banned!" on every write. Malformed JSON → 400. A
wrong Content-Type → 415.

Shapes:
- `HsvConfigInfo = {id: int, playerId: string, name: string, size: int (bytes), isPublic: bool, selected: bool, timeposted: int, timeupdated: int}`
  - `timeposted` / `timeupdated` are unix seconds.
  - `selected` means this config is the owner's `profileSettings.hsvConfigId`.
- `HsvConfigResponse = HsvConfigInfo + {config: <the JSON object itself>}`

Endpoints (POST and PUT send `Content-Type: application/json`):

| Method | Route | Answer |
|---|---|---|
| GET | `/user/hsvconfigs` (credentials) | 200 `HsvConfigInfo[]`, the most recently updated first, metadata only; 401 when logged out |
| GET | `/hsvconfig/{id}` | 200 `HsvConfigResponse` if any of the conditions below holds, else 404 (the same as a missing id) |
| POST | `/hsvconfig` | 200 `HsvConfigInfo`; 400 at the cap ("You can keep up to 20 configs, please delete one first.") or on validation |
| PUT | `/hsvconfig/{id}` | 200 `HsvConfigInfo` with `timeupdated` bumped; 404 if not yours |
| DELETE | `/hsvconfig/{id}` | 200; also clears your `hsvConfigId` if it pointed there; 404 if not yours |

`GET /hsvconfig/{id}` answers when any of these holds:
- the caller is the owner (with credentials);
- `isPublic` is true;
- it is the owner's selected config and the owner's role passes the gating above.

Request bodies:
- `POST /hsvconfig`: `{"name": "...", "config": {...}, "isPublic": false}`; `isPublic` is optional and false by
  default.
- `PUT /hsvconfig/{id}`: any subset of `{name, config, isPublic}`; sending only `name` renames the config.

Writes return metadata only, without the config, so autosave stays cheap. Still debounce autosave PUTs.

Selection, the supporter override:
- `PATCH /user?hsvConfigId=123` (credentials) selects a config. It must be one of your own configs, else 400
  "hsvConfigId is not one of your configs". `PATCH /user?hsvConfigId=` clears it.
- Viewers read `profileSettings.hsvConfigId` from the replay player's data, then `GET /hsvconfig/{id}`, with or without
  credentials. The id is missing when it is unset or stripped by the role gate.
- The `selected` flag in `/user/hsvconfigs` is the raw stored value: a non-supporter can see `selected: true` while their
  public profile doesn't apply it. This is the same as the saber colors today.

Share / import:
- With `isPublic: true`, any link format works in the viewer, e.g. `?hsvConfig=<id>`, read with `GET /hsvconfig/{id}`.
- Importing someone's config into your own list = a GET, then a POST of a copy.

Other:
- An account migration (a Steam ↔ Oculus link) moves the player's configs with their profile settings.
- These routes have no CDN caching, so a GET right after a PUT is fresh.
