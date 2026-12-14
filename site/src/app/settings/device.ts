// The screen the defaults are for (bsr_shell_core::settings::Device), as it is when the settings are made.

export const wide = (): boolean =>
  typeof document !== "undefined" && (document.body?.clientWidth || 0) > 600;

export const phone = (): boolean =>
  typeof matchMedia === "function" &&
  typeof screen !== "undefined" &&
  matchMedia("(pointer: coarse)").matches &&
  Math.min(screen.width, screen.height) < 600;
