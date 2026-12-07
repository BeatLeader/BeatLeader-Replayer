import {createContext} from 'svelte';

// shared/icons.json: each Font Awesome name's SVG markup on a 24-unit grid, drawn with currentColor. On the server the
// page imports the file; in the browser src/app/main.ts passes its copy to the islands.
export type IconPaths = Readonly<Record<string, string>>;

export const [getIcons, setIcons] = createContext<() => IconPaths>();
