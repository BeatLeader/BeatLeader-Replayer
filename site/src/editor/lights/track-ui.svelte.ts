import type { EnvGroup } from "../state/environments.ts";
import { filterElements } from "./groups.ts";
import type { Filter, KeyContent, KeyWrite, Prop, Transition } from "./keys.ts";

class TrackUi {
  open: Set<number> = $state.raw(new Set());
  keys: Set<string> = $state.raw(new Set());
  autoKey = $state(true);
  transition: Transition = $state("ease");
  ease = $state(0);
  elements: Filter | null = $state.raw(null);
  choice = $state("all");
  lights: number[] | null = $state.raw(null);
  lightsGroup: number | null = $state(null);
  anchor: number | null = $state(null);
  hover: number | null = $state(null);
  pending: Partial<Record<Prop, KeyContent>> = $state.raw({});
  pendingAt = $state("");
}

export const trackUi = new TrackUi();

export function toggleOpen(group: number) {
  const open = new Set(trackUi.open);
  if (open.has(group)) open.delete(group);
  else open.add(group);
  trackUi.open = open;
}

export function lightChoices(count: number): [string, string, Filter | null][] {
  const list: [string, string, Filter | null][] = [["all", "all lights", null]];
  if (count > 1) {
    list.push(["odd", "lights 1, 3, 5…", { f: 2, p: 0, t: 2, r: 0 }]);
    list.push(["even", "lights 2, 4, 6…", { f: 2, p: 1, t: 2, r: 0 }]);
    list.push(["first", "first half", { f: 1, p: 2, t: 0, r: 0 }]);
    list.push(["second", "second half", { f: 1, p: 2, t: 1, r: 0 }]);
    for (let i = 0; i < count; i++)
      list.push([`light${i}`, `light ${i + 1}`, { f: 2, p: i, t: 0, r: 0 }]);
  }
  return list;
}

export function chooseNamed(name: string, count: number) {
  const c = lightChoices(count).find((x) => x[0] === name);
  trackUi.choice = c ? c[0] : "all";
  trackUi.elements = c ? c[2] : null;
  trackUi.lights = null;
  trackUi.lightsGroup = null;
}

export function chooseLights(group: EnvGroup, lights: number[]) {
  const list = [...new Set(lights)]
    .filter((e) => e >= 0 && e < group.count)
    .sort((a, b) => a - b);
  const same = (a: number[]) =>
    a.length === list.length && a.every((e, i) => e === list[i]);
  const named = list.length
    ? lightChoices(group.count).find((c) =>
        same(filterElements(c[2], group.count)),
      )
    : lightChoices(group.count)[0];
  if (named) return chooseNamed(named[0], group.count);
  trackUi.choice = "picked";
  trackUi.elements = null;
  trackUi.lights = list;
  trackUi.lightsGroup = group.id;
}

export function chosenLights(count: number): number[] {
  if (trackUi.lights) return trackUi.lights.filter((e) => e < count);
  return filterElements(trackUi.elements, count);
}

export function chosenWrite(
  count: number,
  patch: KeyContent,
): Pick<KeyWrite, "elements" | "patch" | "perElement"> {
  if (!trackUi.lights)
    return { elements: trackUi.elements, patch, perElement: [] };
  return {
    elements: null,
    patch: {},
    perElement: chosenLights(count).map((e) => [e, patch]),
  };
}

export function clearPending() {
  trackUi.pending = {};
  trackUi.pendingAt = "";
}

export function setPending(
  group: EnvGroup,
  beat: number,
  prop: Prop,
  patch: KeyContent,
) {
  const at = `${group.id}:${beat}`;
  const base = trackUi.pendingAt === at ? trackUi.pending : {};
  trackUi.pendingAt = at;
  trackUi.pending = { ...base, [prop]: { ...base[prop], ...patch } };
}

export function pendingFor(
  group: EnvGroup,
  beat: number,
): Partial<Record<Prop, KeyContent>> {
  return trackUi.pendingAt === `${group.id}:${beat}` ? trackUi.pending : {};
}
