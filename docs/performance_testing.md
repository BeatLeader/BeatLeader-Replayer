# Checking performance on another machine

How to find out whether frames queue up behind the GPU on a machine, and whether the fixes for that work there. Each check compares two runs on the **same machine**: close other heavy programs, plug laptops in, use the same replay and window size, and keep the window in front.

What changed:

- **Page, Chromium (Safari did this already):** a frame waits while more than two earlier ones are still on the GPU and the oldest of them is at least 20 ms old, or while more than eight are. Without that, a GPU that can't keep up falls further and further behind, and the browser's own drawing waits behind it: a high frame rate is counted while few frames are shown. Firefox isn't limited, because it reports finished work too late to wait for.
- **Page, all browsers:** a GPU that stays under about 45 fps now gets a smaller canvas (half the pixels, down to 1080p, or one pixel per CSS pixel where that is less). Before, that took less than 25 fps, and Chromium's frame rates hid it. Firefox still needs less than 25 fps.
- **Native app:** with VSync off there is no frame cap. It was twice the display's refresh rate: 480 fps at 240 Hz, 240 fps at 120 Hz.

## The page

1. Open a replay as usual, for example `?scoreId=35645648`. Leave `Frame rate limit` at 0.
2. Open DevTools **in its own window**: docked, it shrinks the canvas.
3. Start playback, paste the script below into the console and wait 30 seconds. Copy the result.
4. Do the same with `&gpuQueue=0` added to the address. That removes the limit, as before the fix.

```js
(async (seconds = 30) => {
  const proto = GPUQueue.prototype, submit = proto.submit, frames = __bsr.frames;
  const queue = await new Promise((ok) => {
    proto.submit = function (...a) { proto.submit = submit; ok(this); return submit.apply(this, a); };
  });
  const dts = [], waits = [], held = __bsr.gpuQueue?.held;
  frames.push = function (f) { dts.push(f.dt); return Array.prototype.push.call(this, f); };
  for (const end = performance.now() + seconds * 1000; performance.now() < end; ) {
    const t = performance.now();
    await queue.onSubmittedWorkDone();
    waits.push(performance.now() - t);
    await new Promise((r) => setTimeout(r, 50));
  }
  delete frames.push;
  dts.sort((a, b) => b - a);
  waits.sort((a, b) => a - b);
  const fps = (a) => Math.round((1000 * a.length) / a.reduce((x, y) => x + y, 0));
  const at = (p) => Math.round(waits[Math.floor((waits.length - 1) * p)] * 10) / 10;
  const gpu = (await navigator.gpu.requestAdapter({ powerPreference: "high-performance" }))?.info;
  const view = document.getElementById("view");
  console.log(JSON.stringify({
    page: location.search, gpu: [gpu?.vendor, gpu?.architecture, gpu?.description].join(" "),
    canvas: view.width + "x" + view.height, canvasLowered: __bsr.gpuBound?.length ?? 0,
    fps: fps(dts), low1: fps(dts.slice(0, Math.ceil(dts.length / 100))), longestMs: Math.round(dts[0]),
    queueMs: { median: at(0.5), p99: at(0.99), max: at(1) },
    held: held === undefined ? "old build" : __bsr.gpuQueue.held - held, browser: navigator.userAgent,
  }, null, 1));
})();
```

| Field | Meaning |
| --- | --- |
| `queueMs` | How long the GPU takes to finish everything it was given: how far behind it is. Firefox's values are too coarse to use. |
| `fps`, `low1` | Frames drawn per second, and the same over the slowest 1% of frames. With `gpuQueue=0` this counts frames handed to the GPU, which can be far more than are shown. |
| `held` | Animation frames skipped because the GPU was behind. |
| `canvas`, `canvasLowered` | The rendered size, and how often it was lowered since the page opened. |
| `gpu` | The GPU the browser offers. On a laptop with two, check that it isn't the integrated one. |

Compare runs only when `canvas` is the same: a lowered canvas makes everything faster. If it was lowered, use a smaller window or set `Resolution scale` lower for both runs.

#### Results:
5080, chrome with no vsync or fps limit
```
{
 "page": "?scoreId=36198558&gpuQueue=0",
 "gpu": "nvidia blackwell ",
 "canvas": "1798x1305",
 "canvasLowered": 0,
 "fps": 747,
 "low1": 151,
 "longestMs": 25,
 "queueMs": {
  "median": 14,
  "p99": 281.4,
  "max": 326
 },
 "held": 0,
 "browser": "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/159.0.0.0 Safari/537.36"
}
{
 "page": "?scoreId=36198558",
 "gpu": "nvidia blackwell ",
 "canvas": "1798x1305",
 "canvasLowered": 0,
 "fps": 288,
 "low1": 51,
 "longestMs": 36,
 "queueMs": {
  "median": 1,
  "p99": 5.7,
  "max": 18.2
 },
 "held": 1337,
 "browser": "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/159.0.0.0 Safari/537.36"
}
{
 "page": "?scoreId=36198558&gpuQueue=4",
 "gpu": "nvidia blackwell ",
 "canvas": "1798x1305",
 "canvasLowered": 0,
 "fps": 538,
 "low1": 52,
 "longestMs": 24,
 "queueMs": {
  "median": 3.8,
  "p99": 8.4,
  "max": 19.7
 },
 "held": 369,
 "browser": "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/159.0.0.0 Safari/537.36"
}
```
5080, chrome with default vsync and fps limiting just holds 240fps, now sometimes dipping when a lot of ui stuff is happening, probably because browser being busy with Svelte is now actually reflected.

new runs after changes:
5080, chrome with no vsync or fps limit
```
{
 "page": "?scoreId=36198558",
 "gpu": "nvidia blackwell ",
 "canvas": "1798x1305",
 "canvasLowered": 0,
 "fps": 634,
 "low1": 56,
 "longestMs": 53,
 "queueMs": {
  "median": 5.7,
  "p99": 14.2,
  "max": 42.2
 },
 "held": 496,
 "browser": "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/159.0.0.0 Safari/537.36"
}
```
5080, chrome with vsync and fps limit
```
{
 "page": "?scoreId=36198558",
 "gpu": "nvidia blackwell ",
 "canvas": "1798x1305",
 "canvasLowered": 0,
 "fps": 239,
 "low1": 147,
 "longestMs": 46,
 "queueMs": {
  "median": 2.5,
  "p99": 8.2,
  "max": 39.8
 },
 "held": 3,
 "browser": "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/159.0.0.0 Safari/537.36"
}
including moving over the timeline, which used to cause no noticeable fps drop:
{
 "page": "?scoreId=36198558",
 "gpu": "nvidia blackwell ",
 "canvas": "1798x1305",
 "canvasLowered": 0,
 "fps": 111,
 "low1": 38,
 "longestMs": 33,
 "queueMs": {
  "median": 15.9,
  "p99": 41.3,
  "max": 54.7
 },
 "held": 0,
 "browser": "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/159.0.0.0 Safari/537.36"
}
```


### Frames actually shown

Only a tool outside the page can count these: PresentMon or CapFrameX on Windows, or DevTools → Rendering → Frame Rendering Stats.

To repeat the test that showed the problem, close Chrome completely, start it with `--disable-gpu-vsync --disable-frame-rate-limit`, and compare the shown frames with and without `&gpuQueue=0`.

### Reading the results

| Machine | The fix works when | It's something else when |
| --- | --- | --- |
| Fast GPU, Chrome without vsync or frame limit | With `gpuQueue=0`, `queueMs` is large and few frames are shown. Without it, `queueMs` is a few frames long and far more are shown. `fps` drops to what the GPU can really draw, which is expected. | `queueMs` stays small with `gpuQueue=0` and still few frames are shown. |
| Slow GPU with stutter (GTX 1070) | `low1` rises and `queueMs` falls. | `low1` stays low while `queueMs` is small. Record a DevTools performance trace of the stutter. |
| Slow on a high-resolution display (M5) | Under 45 fps, `canvasLowered` rises above 0 after a few seconds and `fps` goes up. | `&pixelRatio=0.5` barely changes `fps`: the pixels aren't the limit. |
| Any machine that already ran well | The same `fps` as with `gpuQueue=0`, `held` near 0, `canvasLowered` 0. | `fps` is lower than with `gpuQueue=0` while `queueMs` is small: the limit is too tight there. Try `&gpuQueue=4` or `12` and report it. |

## The native app

1. In Settings → Graphics, turn `VSync` off and leave `Frame rate limit` at 0. The line under VSync says what Off gives on this display. Turn on `FPS counter` in the Player tab.
2. Play the same replay in the last release and in this build, at the same window size, and note the frame rate during play.

| Result | Meaning |
| --- | --- |
| Above twice the refresh rate | The cap was the limit. |
| The same as before, GPU usage near 100% | The GPU is the limit. A smaller window or a lower `Resolution scale` should raise it. |
| The same as before, GPU usage well below 100% | Something else limits it: the CPU, or the system's compositor. Try full screen, and report the result. |

VSync off can now tear on Windows, where it didn't before. `Frame rate limit` still applies with VSync off, and is the way to save power. On Windows `bsr-app --vsync off --present-mode mailbox` gives the earlier behavior, without tearing and up to twice the refresh rate. The app prints the mode in use as a `presentMode` event.

## Reporting

Send both results of the script, or both native frame rates, with the display's resolution and refresh rate, the browser or app version, and the replay used.
