const F2_KEY_CODE = 113;
const ESCAPE_KEY_CODE = 27;

// The hotkeys' help: F2 toggles it, Esc closes it.
export class HotkeyHelp {
  visible = $state(false);
  readonly #onShown: () => void;
  readonly #onHidden: () => void;

  constructor(onShown: () => void, onHidden: () => void) {
    this.#onShown = onShown;
    this.#onHidden = onHidden;
    document.addEventListener("keydown", (event) => {
      if (event.keyCode === F2_KEY_CODE) {
        event.preventDefault();
        if (this.visible) this.hide();
        else this.show();
      }
      if (event.keyCode === ESCAPE_KEY_CODE && this.visible) {
        event.preventDefault();
        this.hide();
      }
    });
  }

  show(): void {
    this.visible = true;
    this.#onShown();
  }

  hide(): void {
    this.visible = false;
    this.#onHidden();
  }
}
