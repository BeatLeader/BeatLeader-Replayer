// The chat's poll / quiz card: collapsed on a narrow page at first; a quiz's leaderboard on demand.
import type {
  CommandError,
  Json,
  PollView,
} from "../../../app/live/shell/index.ts";
import type { ChatPanel } from "./chat-panel.svelte.ts";

const LEADERBOARD_SIZE = 10;

export class ChatPoll {
  view = $state.raw<PollView | null>(null);
  #collapsed: boolean;
  #showBoard = false;
  #boardRefused = false;
  readonly #panel: ChatPanel;

  constructor(panel: ChatPanel, collapsed: boolean) {
    this.#panel = panel;
    this.#collapsed = collapsed;
  }

  draw() {
    this.view = this.#panel.model.pollView(
      {
        pollCollapsed: this.#collapsed,
        showBoard: this.#showBoard,
        boardRefused: this.#boardRefused,
      },
      this.#panel.socket.serverNow(),
    );
  }

  toggle() {
    this.#collapsed = !this.#collapsed;
    this.draw();
  }

  toggleBoard() {
    this.#showBoard = !this.#showBoard;
    if (this.#showBoard) this.#loadLeaderboard();
    this.draw();
  }

  // refused (e.g. to a guest): the leaderboard's link goes, no error
  #loadLeaderboard() {
    this.#panel.socket
      .command("quizLeaderboard", { limit: LEADERBOARD_SIZE })
      .then(
        (answer) => (this.#panel.model.setLeaderboard(answer), this.draw()),
        (error: CommandError) => {
          if (error && error.code === "closed") return;
          this.#boardRefused = true;
          this.#showBoard = false;
          this.draw();
        },
      );
  }

  resetBoard() {
    this.#panel.mod("resetQuizLeaderboard").then(
      () => this.#loadLeaderboard(),
      () => {},
    );
  }

  vote(option: Json) {
    const panel = this.#panel;
    const command = panel.model.voteCommand(option);
    if (command)
      panel.socket
        .command(command.action, command.fields)
        .catch((error: CommandError) => panel.composer.setError(error));
  }

  // revealQuiz's `correct` is needed when the quiz was made without one (the server keeps the one it has otherwise).
  revealMenu(anchor: Element, opener: Event) {
    const panel = this.#panel;
    const pollId = this.view && this.view.id;
    const items = panel.model.revealOptions().map(([correct, label]) => ({
      label,
      warn: false,
      run: () => void panel.mod("revealQuiz", { pollId, correct }),
    }));
    panel.openMenu({ head: "Reveal the answer", items }, anchor, opener);
  }
}
