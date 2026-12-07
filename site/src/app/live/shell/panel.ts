import { CHAT } from "./chat.ts";
import { json, parse, wasm } from "./package.ts";
import type {
  Tab,
  CommandError,
  ShownError,
  Json,
  Menu,
  CommandItemView,
  ChatterItemView,
  Command,
} from "./types.ts";

const PANEL = parse(wasm.panel_tables());
export const BOT_AVATAR: string = PANEL.BOT_AVATAR;
export const POLL_DURATIONS: [number, string][] = PANEL.POLL_DURATIONS;
export const POLL_REVEALS: [number, string][] = PANEL.POLL_REVEALS;
export const DIFFICULTIES: string[] = PANEL.DIFFICULTIES;
export const REQUESTED: string = PANEL.REQUESTED;

export const panelHidden = (
  stream: boolean,
  saved: string | null,
  phone: boolean,
): boolean => wasm.panel_hidden(!!stream, saved ?? undefined, !!phone);
export const countsUnread = (
  hidden: boolean,
  atBottom: boolean,
  tab: Tab,
): boolean => wasm.counts_unread(!!hidden, !!atBottom, tab);
export const unreadBadge = (hidden: boolean, unread: number): string | null =>
  wasm.unread_badge(!!hidden, unread) ?? null;
export const markLefts = (marks: number[], duration: number): number[] =>
  Array.from(
    wasm.mark_lefts(Float64Array.from(marks), duration) as Float64Array,
  );
export const refreshesModList = (action: string): boolean =>
  wasm.refreshes_mod_list(action);
export const shownError = (
  e: CommandError,
  name: string,
  now = Date.now(),
): ShownError => parse(wasm.shown_error(json(e), String(name), now));
export const errorLine = (
  shown: ShownError,
  name: string,
  now = Date.now(),
): string | null => wasm.error_line(json(shown), String(name), now) ?? null;
export const mentionInsert = (value: string, user: Json): string =>
  wasm.mention_insert(value, json(user));
export const timeoutMenu = (user: Json): Menu =>
  parse(wasm.timeout_menu(json(user)));
export const commandItem = (match: Json): CommandItemView =>
  parse(
    wasm.command_item(
      json(match),
      match && match.alias ? String(match.alias) : undefined,
    ),
  );
export const chatterItem = (u: Json): ChatterItemView =>
  parse(wasm.chatter_item(json(u)));
export const dropInsert = (item: Json, command: boolean): string =>
  wasm.drop_insert(json(item), !!command);
export const dropAt = (at: number, count: number): number =>
  wasm.drop_at(at, count);
export const emoteInsert = (
  value: string,
  caret: number,
  code: unknown,
): { text: string; caret: number } =>
  parse(wasm.emote_insert(value, caret, String(code)));
export const slowLabel = (value: string): string =>
  wasm.slow_label(String(value));
export const pollFields = (
  form: {
    quiz: boolean;
    question: string;
    options: [string, boolean][];
    duration: string;
    hideVotes: boolean;
    reveal: string;
  },
  serverNow: number,
): Record<string, Json> => parse(wasm.poll_fields(json(form), serverNow));
export const countText = (value: string): string => wasm.count_text(value);
export const sendFields = (
  input: string,
  replyTo: Json,
  picked: { id: Json; name: Json }[],
): Record<string, Json> | null =>
  parse(wasm.send_fields(input, json(replyTo), json(picked)));

export const requestFields = (
  input: string,
  difficulty: string,
):
  | { fields: Record<string, Json>; error?: undefined }
  | { error: string; fields?: undefined } =>
  parse(wasm.request_fields(String(input), String(difficulty || "")));
export const difficultyOption = (difficulty: string): string =>
  wasm.difficulty_option(difficulty);
export const notePrompt = (item: Json): { question: string; value: string } =>
  parse(wasm.note_prompt(json(item)));
export const noteCommand = (item: Json, note: string): Command =>
  parse(wasm.note_command(json(item), String(note)));

export const ROLES: [string, string][] = CHAT.ROLES;
export const EMOTE_TYPES: string[] = CHAT.EMOTE_TYPES;
export const MAX_ABOUT_LINKS: number = CHAT.MAX_ABOUT_LINKS;
/** PROTOCOL 2.7: POST /stream/emotes/{owner}?code= on the socket's host. Throws for a URL that does not parse. */
export function emoteUploadUrl(
  socketUrl: string,
  owner: string,
  code: string,
): string {
  const url = wasm.emote_upload_url(
    String(socketUrl),
    String(owner),
    String(code),
  );
  if (url !== undefined) return url;
  new URL(socketUrl);
  throw new TypeError("Invalid URL");
}
export const uploadErrorText = (status: number, body: Json): string =>
  wasm.upload_error_text(status, json(body));
export function commandFields({
  name,
  kind,
  response,
  description,
  usage,
  minRole,
  cooldown,
  aliases,
}: Json):
  | { fields: Record<string, Json>; error?: undefined }
  | { error: string; fields?: undefined } {
  const s = (v: unknown) => String(v || "");
  return parse(
    wasm.command_fields(
      json({
        name: s(name),
        kind: s(kind),
        response: s(response),
        description: s(description),
        usage: s(usage),
        minRole: s(minRole),
        cooldown:
          cooldown === undefined || cooldown === null ? "" : String(cooldown),
        aliases: s(aliases),
      }),
    ),
  );
}
export const requestNumber = (
  input: string,
  min: number,
  max: number,
): number | null => wasm.request_number(String(input), min, max) ?? null;
export const newCommand = (): Json => parse(wasm.new_command());
export const commandFormOf = (
  c: Json,
): {
  form: {
    name: string;
    kind: string;
    response: string;
    description: string;
    usage: string;
    minRole: string;
    cooldown: string;
    aliases: string;
  };
  locked: boolean;
} => parse(wasm.command_form_of(json(c)));
export const deleteEmoteFields = (
  emote: Json,
  global: boolean,
): Record<string, Json> =>
  parse(wasm.delete_emote_fields(json(emote), !!global));
export const renamePrompt = (
  emote: Json,
): { question: string; value: string } =>
  parse(wasm.rename_prompt(json(emote)));
export const renameFields = (
  emote: Json,
  global: boolean,
  code: string | null,
):
  | { fields: Record<string, Json>; error?: undefined }
  | { error: string; fields?: undefined }
  | null => parse(wasm.rename_fields(json(emote), !!global, code ?? undefined));
export const uploadProblem = (
  code: string,
  file: { type: string; size: number } | null,
): string | null =>
  wasm.upload_problem(
    String(code),
    file ? String(file.type) : undefined,
    file ? file.size : undefined,
  ) ?? null;
export const uploadedText = (body: Json, code: string): string =>
  wasm.uploaded_text(json(body), String(code));
export const aboutForm = (
  about: Json,
): { description: string; links: [string, string][] } =>
  parse(wasm.about_form(json(about)));
export const aboutFields = (
  description: string,
  rows: [string, string][],
):
  | { fields: Record<string, Json>; error?: undefined }
  | { error: string; fields?: undefined } =>
  parse(wasm.about_fields(String(description), json(rows)));
