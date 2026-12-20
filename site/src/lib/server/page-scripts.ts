import type { PageScripts } from "../../../vite.client.ts";

// app.html's placeholders with the page's startup files: the head's wasm requests and the empty URL's island preloads,
// early.ts preloaded and run, main.ts's graph preloaded and the stylesheets, boot.ts at the body's end.
export function withScripts(html: string, scripts: PageScripts): string {
  const preload = (href: string) =>
    `<link rel="modulepreload" href="${href}" />`;
  const lines = (tags: string[]) => tags.join("\n\t");
  return html
    .replace("%bsr.bootWasm%", scripts.bootWasm)
    .replace("%bsr.wasm%", scripts.wasm)
    .replace("%bsr.start%", JSON.stringify(scripts.start))
    .replace(
      "%bsr.early%",
      lines([
        ...scripts.early.map(preload),
        `<script type="module" async src="${scripts.early[0]}"></script>`,
      ]),
    )
    .replace(
      "%bsr.main%",
      lines([
        ...scripts.main.map(preload),
        `<link rel="stylesheet" href="${scripts.design}" />`,
        `<link rel="stylesheet" href="${scripts.stylesheet}" />`,
      ]),
    )
    .replace(
      "%bsr.boot%",
      `<script type="module" src="${scripts.boot}"></script>`,
    );
}
