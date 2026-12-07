// A path of the page's static files as an absolute URL in the browser: a relative url() in a CSS variable resolves
// against the stylesheet using the variable (a bundled one, elsewhere), not the page.
export function assetUrl(path: string): string {
  return typeof document === "undefined"
    ? path
    : new URL(path, document.baseURI).href;
}
