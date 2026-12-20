import {
  editorView,
  type EditorView,
  type EditorViewState,
  type PreviewNotes,
  type ShownCover,
  type SongViewSource,
  type SongViewSwitches,
} from "../app/page/editor-view.ts";
import type { SongChannel } from "../app/settings/song-view.ts";

export class Preview {
  readonly api: EditorView = editorView();
  updated = false;
  #home: { parent: Node; next: Node | null } | null = null;
  #seekUntil = 0;

  attach(host: HTMLElement) {
    const stage = document.getElementById("stage")!;
    if (stage.parentNode === host) return;
    this.#home ??= { parent: stage.parentNode!, next: stage.nextSibling };
    host.prepend(stage);
  }

  detach() {
    const home = this.#home;
    if (!home) return;
    this.#home = null;
    home.parent.insertBefore(document.getElementById("stage")!, home.next);
  }

  open(files: File[], mode: string, difficulty: string, time: number) {
    this.updated = false;
    this.api.open(files, mode, difficulty, time);
  }

  adopt(cover: ShownCover | null) {
    this.updated = false;
    this.api.adopt(cover);
  }

  update(files: File[], mode: string, difficulty: string) {
    this.updated = true;
    this.api.update(files, mode, difficulty);
  }

  play() {
    this.#seekUntil = 0;
    this.api.play();
  }

  pause() {
    this.api.pause();
  }

  seek(time: number) {
    this.#seekUntil = performance.now() + 300;
    this.api.seek(time);
  }

  seekPending(): boolean {
    return performance.now() < this.#seekUntil;
  }

  rate(rate: number) {
    this.api.rate(rate);
  }

  notes(choice: PreviewNotes) {
    this.api.notes(choice);
  }

  marks(items: Float32Array) {
    this.api.marks(items);
  }

  songView(view: SongViewSwitches | null) {
    this.api.songView(view);
  }

  songSource(source: SongViewSource | null) {
    this.api.songSource(source);
  }

  songChannels(channels: SongChannel[]) {
    this.api.songChannels(channels);
  }

  muteSong(mute: boolean) {
    this.api.muteSong(mute);
  }

  state(): EditorViewState {
    return this.api.state();
  }
}
