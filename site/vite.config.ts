import { fileURLToPath } from "node:url";
import adapterCloudflare from "@sveltejs/adapter-cloudflare";
import adapterStatic from "@sveltejs/adapter-static";
import { sveltekit } from "@sveltejs/kit/vite";
import { defineConfig, type Plugin } from "vite";
import {
  buildClient,
  compositorPage,
  gzipAssets,
  ORT_CONDITIONS,
  type ClientBuild,
  type PageScripts,
} from "./vite.client.ts";

// BSR_STATIC=1: plain files for self-hosting (Docker), the page prerendered and no link previews
const staticBuild = process.env.BSR_STATIC === "1";

const root = fileURLToPath(new URL(".", import.meta.url));

// The source modules as the dev server serves them
const DEV_SCRIPTS: PageScripts = {
  bootWasm: "./src/app/pkg-boot/bsr_boot_web_bg.wasm",
  wasm: "./src/app/pkg/bsr_web_bg.wasm",
  early: ["./src/app/early.ts"],
  main: [],
  start: ["./src/islands/start/mount.ts"],
  design: "./src/app/design.css",
  stylesheet: "./src/app/ui.css",
  boot: "./src/app/boot.ts",
};

// The page's scripts (src/app/ and the islands): in a build, bundled by vite.client.ts into the client output, the startup
// files' names for app.html from virtual:bsr-page-scripts (hooks.server.ts); on the dev server, the source modules, and
// compositor.html with them.
function pageScripts(): Plugin {
  const id = "virtual:bsr-page-scripts";
  // one client build for the server environment (the names) and the client one (the files): each may load this config
  // anew
  const shared = globalThis as { bsrClientBuild?: Promise<ClientBuild> };
  const client = () => (shared.bsrClientBuild ??= buildClient(root));
  let dev = false;
  return {
    name: "bsr-page-scripts",
    configResolved(config) {
      dev = config.command === "serve";
    },
    resolveId(source) {
      return source === id ? `\0${id}` : undefined;
    },
    async load(module) {
      if (module !== `\0${id}`) return;
      return `export default ${JSON.stringify(dev ? DEV_SCRIPTS : (await client()).scripts)};`;
    },
    configureServer(server) {
      server.middlewares.use((req, res, next) => {
        if (req.url?.split("?")[0] !== "/compositor.html") return next();
        res.setHeader("content-type", "text/html; charset=utf-8");
        res.end(
          compositorPage(
            root,
            "./src/app/compositor.css",
            DEV_SCRIPTS.bootWasm,
            ["./src/app/compositor.ts"],
          ),
        );
      });
    },
    async generateBundle() {
      if (this.environment.name !== "client") return;
      for (const file of (await client()).files)
        this.emitFile({
          type: "asset",
          fileName: file.fileName,
          source: file.source,
        });
      delete shared.bsrClientBuild;
    },
  };
}

// A static build has no Worker and so no link previews: the score card's module, with its wasm package that only the
// deploy builds, is left out.
function withoutPreviewCard(): Plugin {
  const stub = "\0bsr-no-preview-card";
  return {
    name: "bsr-without-preview-card",
    enforce: "pre",
    resolveId(source) {
      return source === "#lib/server/card.ts" ? stub : undefined;
    },
    load(module) {
      if (module !== stub) return;
      return 'export function previewCard() { throw new Error("no preview cards in a static build"); }';
    },
  };
}

// tools/serve.py starts the dev server for its own lifetime (BSR_PARENT_PID), also when it is killed
function stopWithParent(): Plugin {
  return {
    name: "bsr-stop-with-parent",
    configureServer(server) {
      const parent = Number(process.env.BSR_PARENT_PID);
      if (!parent) return;
      const timer = setInterval(() => {
        try {
          process.kill(parent, 0);
        } catch {
          clearInterval(timer);
          server.close().finally(() => process.exit(0));
        }
      }, 2000);
      timer.unref();
    },
  };
}

export default defineConfig({
  plugins: [
    stopWithParent(),
    pageScripts(),
    gzipAssets(),
    ...(staticBuild ? [withoutPreviewCard()] : []),
    sveltekit({
      adapter: staticBuild ? adapterStatic() : adapterCloudflare(),
      // the page's static files, served as they are
      files: { assets: "../web" },
      // one page; its links are web/'s files, not pages
      prerender: { crawl: false },
    }),
  ],
  resolve: { conditions: ORT_CONDITIONS },
  define: {
    "import.meta.env.BSR_STATIC": JSON.stringify(staticBuild),
  },
  // tools/serve.py forwards the page's requests here; the page's modules import shared/'s JSON files
  server: {
    host: "127.0.0.1",
    port: 5173,
    strictPort: true,
    fs: { allow: [fileURLToPath(new URL("../shared/", import.meta.url))] },
  },
});
