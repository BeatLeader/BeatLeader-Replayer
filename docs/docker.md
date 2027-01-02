# Running in Docker

```sh
docker compose up --build -d
```

Open `http://127.0.0.1:8080/`, `http://127.0.0.1:8080/?compositor=1` or the checkerboard embedding example at `http://127.0.0.1:8080/examples/compositor.html`.

The Dockerfile builds the wasm modules and the classic environment, builds the page as static files (site/ with BSR_STATIC=1: no link previews; its scripts, wasm and stylesheets under content-hashed names), then serves them with Nginx on port 8080. The build's scripts, stylesheets and wasm are stored next to brotli (quality 11) and gzip (level 9) copies, which Nginx sends to browsers that accept them (Google's ngx_brotli, compiled for the image's own Nginx); the main wasm module goes out at about 1.9 MB instead of 2.8 MB with gzip. Rust and wasm-bindgen versions match the workspace, and each wasm module is built as the deploy workflow's wasm-pack builds it (cargo in the crate's folder, so the lazy modules' size profile applies; the name section stripped). Rendering and audio run in the browser, so the server needs no GPU. Game assets come from BeatLeader's CDN. The image includes the small captured TARF used by the recorded example.

Compose publishes port 8080 on the host's loopback interface by default. Change it with:

```sh
REPLAYX_PORT=8090 docker compose up --build -d
```

For access from other machines set `REPLAYX_BIND_ADDRESS=0.0.0.0`. Put an HTTPS reverse proxy in front of the service for a public domain: WebGPU requires a secure browser context, with localhost as the development exception. Nginx sets no iframe/CSP embedding restrictions, and compositor gaps preserve transparent alpha.

Nginx serves `/healthz`; the image healthcheck probes it. Check startup and logs with:

```sh
docker compose ps
docker compose logs -f replayx
```

The container implements the same `/data/` CDN and `/proxy/` BeatLeader/BeatSaver routes used by localhost development. Its `docker/runtime.ts` (bundled in place of `site/src/app/net/runtime.ts`) enables those routes on public hostnames too, avoiding upstream API CORS failures on a self-hosted domain. Both routes forward only GET/HEAD to the listed HTTPS hosts, verify their certificates, and drop cookies and credentials both ways. `/proxy/` sends no CORS headers: it serves this server's own pages, not other sites' scripts. On a public instance, add rate limits or access control in front of it like any other proxy. The normal static/Cloudflare build keeps its original direct-request behavior. The browser connects to TA/BeatLeader WebSockets directly. Browser CORS rules still apply to TARF and configuration URLs you host elsewhere. To serve your own configuration files, mount a directory without replacing the built application:

```yaml
# compose.override.yml
services:
  replayx:
    volumes:
      - ./viewer-config:/usr/share/nginx/html/config:ro
```

Then use `/?config=/config/match.json`. See [the compositor configuration](compositor.md) and [browser messages](postmessage_protocol.md).

Build without Compose with `docker build -t replayx:local .`, then `docker run --rm -p 127.0.0.1:8080:8080 replayx:local`. BuildKit caches the Rust registry and build outputs. Workspace compilation defaults to one job to fit smaller Docker VMs; set `REPLAYX_BUILD_JOBS` (Compose) or `--build-arg CARGO_BUILD_JOBS=2` when more build memory is available. Build outputs and local notes are excluded from the Docker context.


`node tools/docker-browser-tests.mjs` checks the image through a test hostname, including API/CDN routes and a two-player replay. Set `PUPPETEER_MODULE` and `CHROME_PATH` as in [browser_testing.md](browser_testing.md). `REPLAYX_TEST_PORT` defaults to 8080. The test maps `replayx.test` to localhost and enables a secure-context exception in its temporary browser; public deployments need HTTPS.