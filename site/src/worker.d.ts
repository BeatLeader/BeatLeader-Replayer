// The Worker's own modules (lib/server/card.ts), as adapter-cloudflare gives them (and Node on the dev server).

// a relative `.wasm` import: the compiled module
declare module "*.wasm" {
  const module: WebAssembly.Module;
  export default module;
}

// the bindings: ASSETS serves the page's static files (web/)
declare module "cloudflare:workers" {
  export const env: {
    ASSETS: { fetch(request: Request | URL | string): Promise<Response> };
  };
}
