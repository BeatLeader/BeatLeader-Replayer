import type { Attachment } from "svelte/attachments";
import { on } from "svelte/events";
import type { ChipId } from "./info-types.ts";
import type { ChromeView } from "../view.svelte.ts";

// On touch a tap on the chip toggles its card, but not one inside the card (a press selecting its text).
export function chipEvents(
  ui: ChromeView,
  id: ChipId,
): Attachment<HTMLElement> {
  return (chip) => {
    const fill = () => ui.info.showCard(id);
    const panels = () => requestAnimationFrame(() => ui.emitPanels());
    const offs = [
      ...["pointerenter", "pointerdown", "focusin"].map((type) =>
        on(chip, type, fill),
      ),
      on(chip, "pointerup", (event: PointerEvent) => {
        if (
          event.pointerType === "mouse" ||
          (event.target as Element).closest("a, button, .card")
        )
          return;
        ui.toggleChip(id);
      }),
      ...["mouseenter", "mouseleave", "focusin", "focusout"].map((type) =>
        on(chip, type, panels),
      ),
    ];
    return () => offs.forEach((off) => off());
  };
}
