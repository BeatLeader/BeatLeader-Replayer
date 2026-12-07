// The page's custom model selections as the Custom model blocks show them: src/app/custom-models.svelte.ts registers the
// main view's (the compositor's players have none here). On the server, and until the page's are in, the blocks show the
// default.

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
