// The page's custom model selections as the Custom model blocks show them (the default until the page's are in).

export interface CustomModelView {
  // the status line
  readonly status: string;
  readonly failed: boolean;
  // the "Use uploaded" switch
  readonly enabled: boolean;
  upload(file: File): void;
  setEnabled(on: boolean): void;
}

// by kind: saber, note, wall
export const pageModels: Partial<Record<string, CustomModelView>> = $state({});
