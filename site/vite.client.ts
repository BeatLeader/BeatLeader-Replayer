import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import {
  build,
  defaultClientConditions,
  type LogLevel,
  type Plugin,
  type Rolldown,
} from "vite";

// The page's scripts, workers, wasm and stylesheets in the client build, every name hashed: SvelteKit's immutable folder
// (a year's caching on Cloudflare)
const DIR = "_app/immutable/page";
// the pages that run src/app/'s modules, by their entry modules
const ENTRIES = {
  boot: "src/app/boot.ts",
  early: "src/app/early.ts",
  compositor: "src/app/compositor.ts",
};
// copied as they are, under hashed names
const STYLESHEETS = [
  "src/app/design.css",
  "src/app/ui.css",
  "src/app/compositor.css",
];

export interface ClientFile {
  fileName: string;
  source: string | Uint8Array;
}

export interface ClientChunk {
  fileName: string;
  code: string;
  // the module it is the chunk of, relative to the site (src/islands/start/mount.ts), if any
  facade: string | null;
  modules: string[];
  imports: string[];
}

// onnxruntime-web's default build names its 27 MiB wasm, which the build would copy
export const ORT_CONDITIONS = [
  "onnxruntime-web-use-extern-wasm",
  ...defaultClientConditions,
];

// Cloudflare serves at most 25 MiB a file (onnxruntime's wasm: 27 MiB, 7 MiB gzipped)
export function gzipAssets(): Plugin {
  const prefix = "\0bsr-gzip:";
  let dev = false;
  return {
    name: "bsr-gzip-assets",
    enforce: "pre",
    configResolved(config) {
      dev = config.command === "serve";
    },
    async resolveId(source, importer) {
      if (!source.endsWith("?gzip")) return;
      const file = await this.resolve(
        source.slice(0, -"?gzip".length),
        importer,
        {
          skipSelf: true,
        },
      );
      return file && prefix + file.id;
    },
    load(id) {
      if (!id.startsWith(prefix)) return;
      const file = id.slice(prefix.length);
      if (dev)
        return `export { default } from ${JSON.stringify(`${file}?url`)};`;
      const ref = this.emitFile({
        type: "asset",
        name: `${path.basename(file)}.gz`,
        source: zlib.gzipSync(fs.readFileSync(file), { level: 9 }),
      });
      return `export default import.meta.ROLLUP_FILE_URL_${ref};`;
    },
  };
}

// What the page's head and body load (src/lib/server/page-scripts.ts), URLs relative to the page
export interface PageScripts {
  // the boot package's wasm, requested by the head first
  bootWasm: string;
  // the engine's wasm, requested by the head at once
  wasm: string;
  // early.ts's chunk and its static imports: preloaded, then early.ts runs
  early: string[];
  // boot.ts's and main.ts's static graphs beyond `early`: preloaded
  main: string[];
  // the start page island's static graph beyond the others: preloaded on the empty URL
  start: string[];
  design: string;
  stylesheet: string;
  // the body's last script, which imports main.ts
  boot: string;
}

export interface ClientBuild {
  files: ClientFile[];
  chunks: ClientChunk[];
  scripts: PageScripts;
}

const posix = (file: string) => file.replaceAll("\\", "/");

// no CSS pipeline: the bytes are the source's
function stylesheets(root: string): Plugin {
  return {
    name: "bsr-stylesheets",
    buildStart() {
      for (const file of STYLESHEETS) {
        this.emitFile({
          type: "asset",
          name: path.basename(file),
          originalFileName: file,
          source: fs.readFileSync(path.join(root, file)),
        });
      }
    },
  };
}

// src/app/compositor.html with its stylesheet, the boot package's wasm its head requests and its script's chunk graph (the
// script's own chunk first): the built ones, or the source files on the dev server
export function compositorPage(
  root: string,
  stylesheet: string,
  bootWasm: string,
  script: string[],
): string {
  const template = fs.readFileSync(
    path.join(root, "src/app/compositor.html"),
    "utf8",
  );
  const eol = template.includes("\r\n") ? "\r\n" : "\n";
  const html = template
    .replace(
      '<link rel="stylesheet" href="./compositor.css" />',
      `<link rel="stylesheet" href="${stylesheet}" />`,
    )
    .replace('fetch("./pkg-boot/bsr_boot_web_bg.wasm")', `fetch("${bootWasm}")`)
    .replace(
      /^([ \t]*)<script type="module" src="\.\/compositor\.ts"><\/script>/m,
      (_, indent: string) =>
        [
          ...script
            .slice(1)
            .map((href) => `<link rel="modulepreload" href="${href}" />`),
          `<script type="module" src="${script[0]}"></script>`,
        ]
          .map((line) => indent + line)
          .join(eol),
    );
  if (
    !html.includes(stylesheet) ||
    !html.includes(`fetch("${bootWasm}")`) ||
    !html.includes(script[0])
  )
    throw new Error(
      "compositor.html: its stylesheet, boot package or script tag changed",
    );
  return html;
}

// src/app/'s modules and the Svelte islands they import, one module graph: the page (boot.ts, with early.ts started from
// the head) and compositor.html; workers, wasm and the lazy islands and modules as chunks and assets of their own.
export async function buildClient(
  root: string,
  logLevel: LogLevel = "warn",
): Promise<ClientBuild> {
  const result = await build({
    configFile: false,
    root,
    base: "./",
    logLevel,
    plugins: [svelte(), stylesheets(root), gzipAssets()],
    resolve: { conditions: ORT_CONDITIONS },
    // the workers are module workers
    worker: { format: "es", plugins: () => [gzipAssets()] },
    build: {
      write: false,
      // the source's syntax as it is (the page ran its modules unbundled)
      target: "esnext",
      assetsDir: DIR,
      // import() as written: Vite's preload helper would add <link>s whose load failures the head's start guard reports
      modulePreload: false,
      rolldownOptions: {
        input: ENTRIES,
        output: {
          entryFileNames: `${DIR}/[name]-[hash].js`,
          // an island's chunk named by its folder (several islands have a mount.ts), Svelte's runtime as svelte
          chunkFileNames: (chunk) => {
            const island = chunk.facadeModuleId?.match(
              /islands[\\/]([^\\/]+)[\\/][^\\/]+$/,
            )?.[1];
            if (island) return `${DIR}/${island}-[name]-[hash].js`;
            const packages = chunk.moduleIds.map(
              (id) => id.match(/[\\/]node_modules[\\/]([^\\/]+)[\\/]/)?.[1],
            );
            if (packages.includes("svelte") && packages.every(Boolean))
              return `${DIR}/svelte-[hash].js`;
            return `${DIR}/[name]-[hash].js`;
          },
          assetFileNames: `${DIR}/[name]-[hash][extname]`,
        },
      },
    },
  });
  const output = (
    Array.isArray(result) ? result : "output" in result ? [result] : []
  ).flatMap((o) => o.output);
  const relative = (id: string) => posix(path.relative(root, id));
  const chunks: ClientChunk[] = output.flatMap((file) =>
    file.type === "chunk"
      ? [
          {
            fileName: file.fileName,
            code: file.code,
            facade: file.facadeModuleId && relative(file.facadeModuleId),
            modules: file.moduleIds.map(relative),
            imports: file.imports,
          },
        ]
      : [],
  );
  const assets = output.filter(
    (file): file is Rolldown.OutputAsset => file.type === "asset",
  );

  const owners = new Map<string, string>();
  for (const chunk of chunks) {
    for (const id of chunk.modules) {
      if (owners.has(id))
        throw new Error(
          `client build: ${id} in ${owners.get(id)} and ${chunk.fileName}`,
        );
      owners.set(id, chunk.fileName);
    }
  }

  // the chunk holding a module and the chunks it imports statically, that chunk first
  const graph = (module: string) => {
    const owner = owners.get(module);
    if (!owner) throw new Error(`client build: no chunk holds ${module}`);
    const seen = new Set<string>();
    const walk = (fileName: string) => {
      if (seen.has(fileName)) return;
      seen.add(fileName);
      for (const next of chunks.find((c) => c.fileName === fileName)!.imports)
        walk(next);
    };
    walk(owner);
    return [...seen];
  };
  const assetOf = (source: string) => {
    const asset = assets.find((a) =>
      a.originalFileNames.some((name) => posix(name).endsWith(source)),
    );
    if (!asset) throw new Error(`client build: no asset for ${source}`);
    return asset.fileName;
  };
  const url = (fileName: string) => `./${fileName}`;

  const early = graph(ENTRIES.early);
  const boot = graph(ENTRIES.boot);
  const main = [...graph("src/app/main.ts"), ...boot.slice(1)].filter(
    (file, i, all) => !early.includes(file) && all.indexOf(file) === i,
  );
  const start = graph("src/islands/start/mount.ts").filter(
    (file) => !early.includes(file) && !main.includes(file),
  );
  const bootWasm = url(assetOf("src/app/pkg-boot/bsr_boot_web_bg.wasm"));
  const scripts: PageScripts = {
    bootWasm,
    wasm: url(assetOf("src/app/pkg/bsr_web_bg.wasm")),
    early: early.map(url),
    main: main.map(url),
    start: start.map(url),
    design: url(assetOf("src/app/design.css")),
    stylesheet: url(assetOf("src/app/ui.css")),
    boot: url(boot[0]),
  };

  const html = compositorPage(
    root,
    url(assetOf("src/app/compositor.css")),
    bootWasm,
    graph(ENTRIES.compositor).map(url),
  );

  // early.ts's entry chunk only re-exports the chunk holding it (main.ts imports it too), which the head runs itself
  const unused = chunks.find(
    (c) =>
      c.facade === ENTRIES.early &&
      !c.modules.length &&
      !chunks.some((other) =>
        other.code.includes(path.posix.basename(c.fileName)),
      ),
  )?.fileName;
  const files: ClientFile[] = [
    ...output.flatMap((file) =>
      file.fileName === unused
        ? []
        : [
            {
              fileName: file.fileName,
              source: file.type === "chunk" ? file.code : file.source,
            },
          ],
    ),
    { fileName: "compositor.html", source: html },
  ];
  return {
    files,
    chunks: chunks.filter((c) => c.fileName !== unused),
    scripts,
  };
}
