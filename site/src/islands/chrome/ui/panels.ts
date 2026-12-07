// The page's open panels (the bar stays shown while one is open; the overlay reports them as regions).
const byId = (id: string) => document.getElementById(id)!;

const pickerOpen = () => byId("playlistPicker").classList.contains("open");

export function openPanels(menu: HTMLElement | null): Element[] {
  const open: Element[] = [];
  const container = byId("settingsContainer");
  if (container.classList.contains("settingsActive")) open.push(container);
  document
    .querySelectorAll(".popoverHost.open > .popover")
    .forEach((popover) => open.push(popover));
  document
    .querySelectorAll(
      ".chip.open > .card, .chip:hover > .card, .chip:focus-within > .card",
    )
    .forEach((card) => !open.includes(card) && open.push(card));
  if (menu) open.push(menu);
  // the "Add to playlist" dialog; its backdrop is no region: the page under it stays the host's
  if (pickerOpen()) open.push(byId("playlistPickerDialog"));
  const picker = document.getElementById("previewPicker");
  if (picker && !picker.hidden) open.push(picker);
  return open;
}

// The open panels and those still playing their exit transition, so a closing panel keeps its overlay region until it
// is gone.
export function shownPanels(menu: HTMLElement): HTMLElement[] {
  const all = [
    byId("settingsContainer"),
    ...document.querySelectorAll<HTMLElement>(".popover"),
    ...document.querySelectorAll<HTMLElement>(".card"),
    menu,
    ...document.querySelectorAll<HTMLElement>(".previewPicker, .liveCard"),
  ];
  const shown = all.filter((el) => el.getClientRects().length > 0);
  if (pickerOpen()) shown.push(byId("playlistPickerDialog"));
  return shown;
}
