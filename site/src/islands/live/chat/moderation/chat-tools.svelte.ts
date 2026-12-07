// The chat's tools for moderators and the streamer (PROTOCOL 2.5-2.7, 2.9): request settings, commands, emotes, about.
import {
  aboutFields,
  commandFields,
  deleteEmoteFields,
  emoteUploadUrl,
  errorText,
  newCommand,
  renameFields,
  renamePrompt,
  requestNumber,
  uploadErrorText,
  uploadProblem,
  uploadedText,
  type EmoteCell,
  type Json,
  type RequestRow,
  type ToolsView,
} from "../../../../app/live/shell/index.ts";
import type { ChatPanel } from "../chat-panel.svelte.ts";

export class ChatTools {
  panel: ChatPanel;
  editingAbout = $state(false);
  // the command being edited (null: none)
  editing = $state.raw<Json | null>(null);
  view = $state.raw<ToolsView | null>(null);
  emoteBusy = false;
  // what the tools said last
  note: { text: string; at: number } | null = null;

  constructor(panel: ChatPanel) {
    this.panel = panel;
  }

  draw() {
    this.view = this.panel.model.toolsView(
      this.note,
      Date.now(),
      this.panel.live.name,
      this.emoteBusy,
    );
  }

  act(action: string, fields: Record<string, Json> = {}): Promise<Json> {
    return this.panel.mod(action, fields);
  }

  say(text: string) {
    this.note = text ? { text, at: Date.now() } : null;
    if (this.panel.moderation.open) this.panel.moderation.draw();
  }

  setRequests(fields: Record<string, Json>) {
    this.act("requestSettings", fields).catch(() => {});
  }

  // a number outside the setting's range: the input shows the setting again
  setNumber(
    row: Extract<RequestRow, { kind: "number" }>,
    input: HTMLInputElement,
  ) {
    const value = requestNumber(input.value, row.min, row.max);
    if (value === null) input.value = row.value;
    else this.setRequests({ [row.key]: value });
  }

  edit(command: Json) {
    this.editing = { ...command };
    this.panel.moderation.draw();
  }

  newCommand() {
    this.edit(newCommand());
  }

  cancelEdit() {
    this.editing = null;
    this.panel.moderation.draw();
  }

  saveCommand(form: Record<string, string>, refused: (text: string) => void) {
    const command = commandFields(form);
    if (command.error !== undefined) return refused(command.error);
    this.act("setCommand", command.fields).then(
      () => {
        this.editing = null;
        this.say(`${command.fields.name} saved.`);
      },
      (e) => refused(errorText(e)),
    );
  }

  deleteCommand(command: Json) {
    this.act("deleteCommand", { name: command.name }).catch(() => {});
  }

  rename(cell: EmoteCell) {
    const prompt = renamePrompt(cell.emote);
    const renamed = renameFields(
      cell.emote,
      cell.global,
      window.prompt(prompt.question, prompt.value),
    );
    if (!renamed) return;
    if (renamed.error !== undefined) return this.say(renamed.error);
    this.act("renameEmote", renamed.fields).catch(() => {});
  }

  deleteEmote(cell: EmoteCell) {
    this.act("deleteEmote", deleteEmoteFields(cell.emote, cell.global)).catch(
      () => {},
    );
  }

  upload(code: string, file: File | null, global: boolean) {
    const problem = uploadProblem(
      code,
      file && { type: file.type, size: file.size },
    );
    if (problem || !file) return this.say(problem || "");
    const live = this.panel.live;
    const url = emoteUploadUrl(
      live.url,
      global ? "global" : live.playerId,
      code,
    );
    this.emoteBusy = true;
    this.panel.moderation.draw();
    // the new emote's image URL comes in its channelInfo event (never built here); the BeatLeader cookie logs in
    fetch(url, {
      method: "POST",
      body: file,
      headers: { "Content-Type": file.type },
      credentials: "include",
    })
      .then(async (response) => {
        const body = await response.json().catch(() => ({}));
        if (!response.ok) throw { status: response.status, body };
        return body;
      })
      .then(
        (body) => {
          this.emoteBusy = false;
          this.say(uploadedText(body, code));
        },
        (error) => {
          this.emoteBusy = false;
          this.say(
            uploadErrorText(
              error && error.status ? error.status : 0,
              error && error.body,
            ),
          );
        },
      );
  }

  saveAbout(
    description: string,
    links: [string, string][],
    refused: (text: string) => void,
  ) {
    const about = aboutFields(description, links);
    if (about.error !== undefined) return refused(about.error);
    this.panel.socket.command("setAbout", about.fields).then(
      () => {
        this.editingAbout = false;
        this.panel.drawAbout();
      },
      (e) => refused(errorText(e)),
    );
  }

  cancelAbout() {
    this.editingAbout = false;
    this.panel.drawAbout();
  }
}
