// A running vote on the playlist's items: its box above the items, each item's pick and tally, the ballot.
import { bodyOf, statusOf } from "../api.ts";
import type {
  PlaylistData,
  Vote,
  VoteBoxView,
  VoteOptionView,
} from "../library.ts";
import type { PlaylistPanel } from "./playlist-panel.svelte.ts";
import type { PlaylistClient } from "./types.ts";

const TICK_MS = 1000;
const POLL_INTERVAL = 30000;

export class PlaylistVote {
  box = $state.raw<VoteBoxView | null>(null);
  time = $state("");
  timeTitle = $state<string>();
  // by item id
  parts = $state.raw<ReadonlyMap<number, VoteOptionView>>(new Map());
  endConfirming = $state(false);
  readonly #panel: PlaylistPanel;
  readonly #client: () => PlaylistClient;
  #vote: Vote | null = null;
  #picks: number[] = [];
  #busy = false;
  #loadingId: number | null = null;
  #timer: ReturnType<typeof setInterval> | null = null;
  #polledAt = 0;

  constructor(panel: PlaylistPanel, client: () => PlaylistClient) {
    this.#panel = panel;
    this.#client = client;
  }

  get #library() {
    return this.#client().services.library;
  }

  // the playlist reloaded: the tally is asked for again at the next tick
  pollSoon() {
    this.#polledAt = 0;
  }

  sync() {
    const playlist = this.#panel.playlist;
    const summary = playlist && playlist.vote;
    if (!this.#library.voteRunning(summary)) this.close();
    else if (this.#vote && this.#vote.id === summary?.id) this.render();
    else if (summary && this.#loadingId !== summary.id) this.load(summary.id);
  }

  #path(voteId: number, action = ""): string {
    const panel = this.#panel;
    return this.#library.votePath(
      panel.playlistId as string,
      (panel.playlist as PlaylistData).id as number,
      voteId,
      action,
    );
  }

  async load(voteId: number) {
    const { api, services } = this.#client();
    this.close();
    this.#loadingId = voteId;
    try {
      const [vote, id] = await Promise.all([
        api<Vote>(this.#path(voteId)),
        services.loginId(),
      ]);
      if (this.#loadingId !== voteId) return;
      this.#panel.isLoggedIn = !!id;
      this.#apply(vote, true);
      this.#polledAt = Date.now();
      this.#timer = setInterval(() => this.#tick(), TICK_MS);
    } catch {
      if (this.#loadingId === voteId)
        this.#panel.flash("Couldn't load the vote.", true);
    }
    if (this.#loadingId === voteId) this.#loadingId = null;
  }

  #apply(vote: Vote, resetPicks: boolean) {
    this.#vote = vote;
    if (resetPicks) this.#picks = [...new Set(vote.myChoices || [])];
    this.render();
  }

  close() {
    if (this.#timer) clearInterval(this.#timer);
    this.#timer = null;
    this.#loadingId = null;
    if (this.#vote) {
      this.#vote = null;
      this.render();
    }
  }

  #tick() {
    const vote = this.#vote;
    const panel = this.#panel;
    if (!vote || !this.#library.voteRunning(vote)) {
      this.close();
      panel.reload();
      return;
    }
    if (vote.endsAt) this.time = this.#library.voteTime(vote);
    // the tally and the viewer's choices again while the panel shows
    if (
      panel.active &&
      !document.hidden &&
      Date.now() - this.#polledAt > POLL_INTERVAL
    ) {
      this.#polledAt = Date.now();
      const voteId = vote.id;
      this.#client()
        .api<Vote>(this.#path(voteId))
        .then(
          (vote) =>
            this.#vote && this.#vote.id === voteId && this.#apply(vote, false),
          () => {},
        );
    }
  }

  togglePick(optionId: number) {
    const vote = this.#vote;
    if (
      !vote ||
      !this.#library.canPick(vote, this.#panel.isLoggedIn) ||
      this.#busy
    )
      return;
    this.#picks = this.#library.togglePick(vote, this.#picks, optionId);
    this.render();
  }

  // The ballot: the picks (none takes the vote back).
  async submitBallot(optionIds: number[]) {
    const vote = this.#vote;
    if (!vote) return;
    const library = this.#library;
    const panel = this.#panel;
    const voted = library.hasVoted(vote);
    const voteId = vote.id;
    this.#busy = true;
    this.render();
    try {
      const answer = await this.#client().api<Vote>(
        this.#path(voteId, "/ballot"),
        { method: "PUT", body: { optionIds } },
      );
      if (this.#vote && this.#vote.id === voteId) {
        this.#apply(answer, true);
        panel.flash(library.ballotMessage(optionIds.length, voted));
      }
    } catch (error) {
      panel.flash(library.ballotError(statusOf(error), bodyOf(error)), true);
    }
    this.#busy = false;
    this.render();
  }

  submitPicks() {
    this.submitBallot([...this.#picks]);
  }

  async end() {
    const vote = this.#vote;
    if (!vote) return;
    const panel = this.#panel;
    try {
      await this.#client().api(this.#path(vote.id, "/end"), {
        method: "POST",
      });
      panel.flash("Vote ended. Its results are on the playlist page.");
      this.close();
      panel.reload();
    } catch (error) {
      panel.flash(this.#library.endError(statusOf(error), bodyOf(error)), true);
    }
  }

  render() {
    this.endConfirming = false;
    const vote = this.#vote;
    const panel = this.#panel;
    if (!vote || !panel.playlist) {
      this.box = null;
      this.parts = new Map();
      return;
    }
    const view = this.#library.voteView(vote, this.#picks, {
      loggedIn: !!panel.isLoggedIn,
      owner: panel.playlist.role === "owner",
      canEdit: panel.canEdit(),
      maps: panel.isMapPlaylist(),
      busy: this.#busy,
    });
    this.box = view.box;
    this.time = view.box.time;
    this.timeTitle = vote.endsAt
      ? "Ends " + new Date(vote.endsAt * 1000).toLocaleString()
      : undefined;
    this.parts = new Map(view.options.map((option) => [option.itemId, option]));
  }
}
