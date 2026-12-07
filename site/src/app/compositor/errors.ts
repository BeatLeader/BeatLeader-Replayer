import { compositor } from "./state.ts";
export const errorText = (error: unknown) =>
  String((error as Error)?.message || error);

export function report(error: unknown) {
  const text = errorText(error);
  compositor.diagnostics.errors.push(text);
  compositor.page.error = text;
  console.error("compositor", error);
}
