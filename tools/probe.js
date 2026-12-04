// Headless Chrome probe for the Rust player: loads the page, waits for playback (a replay or ?playlist= URL: the page's
// timing mark `playback`; an environment only: 10 frames), samples frames for --secs, reports the load timings, adapter,
// frame CPU and HTTP errors, and saves a screenshot.
//   node tools/probe.js [--url http://127.0.0.1:3020/] [--secs 3] [--shot out.png] [--timeout 120] [--w 1280 --h 720]
//   [--seek <s>]   after playback starts: seek there, then sample
//   [--pause]      after sampling: pause, check the song time holds, resume
//   [--eval <js>] [--evalFile <file.js>]  after playback starts: page script (the file's after --eval); prints its value
//   [--evalTop <js>]  the same in the top page (with --host: the host page)
//   [--upload "a.bsor;b.zip"]  open local files through the page's file input (on the empty page)
//   [--profile <dir>]  keep this Chrome profile (warm shader and HTTP caches); default a fresh one per run
//   [--throttle <kbit/s> --latency <ms>]  network emulation
//   [--throttleUrl <URL pattern> --throttleKbps <kbit/s>]  network emulation of matching requests only
//   [--benchOut <file.json>]  with a ?bench=<fps> URL (the page's frame-cost sweep): waits for the sweep, prints its
//                  summary and writes every frame's record to the file
//   [--noAutoplay]  keep the page's "Autoplay on load" setting (default: on, so playback starts without a click)
//   [--settings <json>]  page settings merged into localStorage "settings" before the page loads
//   [--strictNet]  abort requests to hosts other than this page, BeatLeader and BeatSaver
//   [--before <js>] [--beforeFile <file.js>]  page script run before the page's own scripts
//   [--click "x,y;x,y"] [--key "Shift+KeyF;F2"] [--mouse x,y]  before the screenshot: clicks, key presses (puppeteer key
//                  names, + for modifiers), then the mouse left at x,y
//   [--wait <js>]  before the screenshot: wait until the page expression is truthy; prints its value
//   [--trace <file.json>]  a Chrome performance trace from the page load to playback (tools/longtasks.py)
//   [--host]       the URL embeds the player (web/overlay-test.html): the player is the iframe whose URL has overlay=1;
//                  playback, stats and --eval there, clicks / keys / the mouse in the page
//   CHROME_PATH and PUPPETEER_MODULE select a local Chromium executable and puppeteer-core installation.
//   [--script <file.js>]  after sampling: a Node module exporting async (page, {player, args, log}) => result, printed
//                  as "script: <json>"
//   [--net]        CDP request log: at the end (also after a failure) "net:" with the count, the open requests (age,
//                  status, bytes, type, URL, Range) and the longest connection waits
//   [--failEvalFile <file.js>]  after a failure: page script whose value is printed as "fail state: <json>"
//   [--loadTimeout <s>]  the page's load event (default 60)
//   [--backgroundThrottling]  keep Chrome's throttling of hidden pages (puppeteer turns it off)
//   [--pidFile <file>]  Chrome's PID written there   [--chromeArgs "<flags>"]  extra Chrome flags
const puppeteer = require(process.env.PUPPETEER_MODULE || 'puppeteer-core');
const path = require('path');
const fs = require('fs');

const args = {};
for (let i = 2; i < process.argv.length; i++) {
	const a = process.argv[i];
	if (a.startsWith('--')) {
		const n = process.argv[i + 1];
		args[a.slice(2)] = n !== undefined && !n.startsWith('--') ? process.argv[++i] : true;
	}
}
const URL = args.url || 'http://127.0.0.1:3020/';
const SECS = +(args.secs || 3);
const TIMEOUT = +(args.timeout || 120) * 1000;
const PROFILE = args.profile ? path.resolve(String(args.profile)) : path.join(process.env.TEMP || '/tmp', 'bsrr-probe-' + process.pid);

(async () => {
	const browser = await puppeteer.launch({
		executablePath: process.env.CHROME_PATH || (process.platform === 'win32' ? 'C:/Program Files/Google/Chrome/Application/chrome.exe' : process.platform === 'darwin' ? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome' : '/usr/bin/chromium'),
		headless: 'new',
		ignoreDefaultArgs: args.backgroundThrottling ? ['--disable-background-timer-throttling', '--disable-backgrounding-occluded-windows', '--disable-renderer-backgrounding'] : [],
		args: [
			'--no-sandbox',
			'--user-data-dir=' + PROFILE,
			'--mute-audio',
			'--enable-unsafe-webgpu',
			// the song clock needs a running AudioContext without a click
			'--autoplay-policy=no-user-gesture-required',
			...(args.chromeArgs ? String(args.chromeArgs).split(' ') : []),
		],
	});
	const errors = [];
	const http = [];
	const requests = new Map();
	const netStart = Date.now();
	let page = null;
	// a hung probe is stopped by this PID
	const chromePid = browser.process() ? browser.process().pid : null;
	console.log('chrome pid', chromePid);
	if (args.pidFile) fs.writeFileSync(String(args.pidFile), String(chromePid));
	try {
		page = await browser.newPage();
		if (args.net) {
			const cdp = await page.target().createCDPSession();
			await cdp.send('Network.enable');
			cdp.on('Network.requestWillBeSent', e => {
				const h = e.request.headers || {};
				requests.set(e.requestId, {url: e.request.url.replace(/^https?:\/\/(127\.0\.0\.1|localhost):\d+/, ''), range: h.Range || h.range || null, type: e.type || '', at: Date.now() - netStart, issued: e.timestamp, status: null, bytes: 0, done: false});
			});
			cdp.on('Network.responseReceived', e => {
				const r = requests.get(e.requestId);
				if (!r) return;
				r.status = e.response.status;
				// the wait for a connection (DevTools' queueing + stalled): from issue to connect, or send on a reused one
				const t = e.response.timing;
				if (t && r.issued) r.wait = Math.round((t.requestTime - r.issued) * 1000 + (t.connectStart >= 0 ? t.connectStart : t.sendStart));
			});
			cdp.on('Network.dataReceived', e => {
				const r = requests.get(e.requestId);
				if (r) r.bytes += e.encodedDataLength || e.dataLength || 0;
			});
			cdp.on('Network.loadingFinished', e => {
				const r = requests.get(e.requestId);
				if (r) r.done = true;
			});
			cdp.on('Network.loadingFailed', e => {
				const r = requests.get(e.requestId);
				if (r) (r.done = true), (r.failed = e.errorText);
			});
		}
		const preset = Object.assign(args.noAutoplay ? {} : {autoplayOnLoad: true}, args.settings ? JSON.parse(String(args.settings)) : {});
		await page.evaluateOnNewDocument(preset => {
			try {
				const s = JSON.parse(localStorage.getItem('settings') || '{}');
				localStorage.setItem('settings', JSON.stringify(Object.assign(s, preset)));
			} catch (e) {}
		}, preset);
		if (args.before) await page.evaluateOnNewDocument(String(args.before));
		if (args.beforeFile) await page.evaluateOnNewDocument(fs.readFileSync(String(args.beforeFile), 'utf8'));
		if (args.strictNet) {
			const allowed = /^(https?:\/\/(127\.0\.0\.1|localhost)(:\d+)?\/|https:\/\/([a-z0-9.-]+\.)?(beatleader\.(com|xyz|net|pro)|beatsaver\.com)\/|data:|blob:)/;
			await page.setRequestInterception(true);
			page.on('request', r => (allowed.test(r.url()) ? r.continue() : (http.push('blocked ' + r.url().slice(0, 120)), r.abort())));
		}
		await page.setViewport({width: +(args.w || 1280), height: +(args.h || 720), deviceScaleFactor: 1});
		page.on('pageerror', e => errors.push('pageerror: ' + String((e && e.stack) || e).slice(0, 400)));
		page.on('console', m => {
			if (m.type() === 'error' || m.type() === 'warning' || m.type() === 'warn') errors.push(m.type() + ': ' + m.text().slice(0, 400));
		});
		page.on('response', r => {
			if (r.status() >= 400) http.push(`${r.status()} ${r.url().slice(0, 200)}`);
		});
		page.on('requestfailed', r => {
			const f = r.failure();
			if (!f || f.errorText !== 'net::ERR_ABORTED') http.push(`failed ${r.url().slice(0, 200)} ${f && f.errorText}`);
		});
		if (args.throttleUrl) {
			const cdp = await page.target().createCDPSession();
			await cdp.send('Network.enable');
			const bps = (+(args.throttleKbps || 100) * 1000) / 8;
			await cdp.send('Network.emulateNetworkConditionsByRule', {
				offline: false,
				matchedNetworkConditions: [{urlPattern: String(args.throttleUrl), latency: 20, downloadThroughput: bps, uploadThroughput: bps}],
			});
		}
		if (args.throttle) {
			const cdp = await page.target().createCDPSession();
			const bps = (+args.throttle * 1000) / 8;
			await cdp.send('Network.emulateNetworkConditions', {offline: false, latency: +(args.latency || 40), downloadThroughput: bps, uploadThroughput: bps});
		}
		if (args.trace) await page.tracing.start({path: String(args.trace), categories: ['devtools.timeline', 'disabled-by-default-devtools.timeline', 'v8.execute', 'blink.user_timing']});
		await page.goto(URL, {waitUntil: 'load', timeout: +(args.loadTimeout || 60) * 1000});
		let target = page;
		if (args.host) {
			const deadline = Date.now() + TIMEOUT;
			while (!(target = page.frames().find(f => /[?&]overlay=1/.test(f.url())))) {
				if (Date.now() > deadline) throw new Error('no player frame');
				await new Promise(r => setTimeout(r, 100));
			}
		}
		const replay = !!args.host || /[?&](scoreId|link|map|playlist|tarfPath|tarfpath|taLive|live|config)=/.test(URL);
		await target.waitForFunction(
			replay => {
				const b = window.__bsr;
				if (document.getElementById('error').style.display === 'flex') return true;
				if (!b) return false;
				return replay ? b.timing.playback !== undefined : b.frames.length > 10 && !!b.player;
			},
			{timeout: TIMEOUT, polling: 50},
			replay
		);
		if (args.trace) await page.tracing.stop();
		if (args.upload) {
			const input = await target.$('#file');
			await input.uploadFile(...String(args.upload).split(';'));
			await target.waitForFunction(() => window.__bsr.timing.playback !== undefined || document.getElementById('error').style.display === 'flex', {timeout: TIMEOUT, polling: 50});
		}
		if (args.eval) {
			const ev = await target.evaluate(String(args.eval));
			if (ev !== undefined) console.log('eval: ' + JSON.stringify(ev));
		}
		if (args.evalFile) {
			const ev = await target.evaluate(fs.readFileSync(String(args.evalFile), 'utf8'));
			if (ev !== undefined) console.log('eval: ' + JSON.stringify(ev));
		}
		if (args.evalTop) {
			const ev = await page.evaluate(String(args.evalTop));
			if (ev !== undefined) console.log('evalTop: ' + JSON.stringify(ev));
		}
		if (args.seek !== undefined) {
			await target.evaluate(t => window.__bsr.song.seek(t), +args.seek);
			await new Promise(r => setTimeout(r, 500));
		}
		if (/[?&]bench=/.test(URL)) {
			await target.waitForFunction(() => window.__bsr.benchDone || document.getElementById('error').style.display === 'flex', {timeout: TIMEOUT, polling: 200});
			const b = await target.evaluate(() => {
				const rec = window.__bsr.bench || [];
				const cpu = rec.map(x => x.cpu).sort((x, y) => x - y);
				const q = p => cpu[Math.min(cpu.length - 1, Math.floor(cpu.length * p))];
				const names = ['game', 'lights', 'tracks', 'applyLights', 'objects', 'render'];
				const mean = names.map((_, k) => rec.reduce((s, x) => s + x.split[k], 0) / Math.max(1, rec.length));
				const r3 = v => Math.round(v * 1000) / 1000;
				const fmt = x => ({t: r3(x.t), cpu: r3(x.cpu), split: Object.fromEntries(names.map((n, k) => [n, r3(x.split[k])]))});
				const worst = rec.slice().sort((x, y) => y.cpu - x.cpu).slice(0, 10).map(fmt);
				// 5 s windows by their 95th percentile frame
				const win = new Map();
				for (const x of rec) {
					const k = Math.floor(x.t / 5) * 5;
					if (!win.has(k)) win.set(k, []);
					win.get(k).push(x);
				}
				const windows = [...win.entries()]
					.map(([k, xs]) => {
						const c = xs.map(x => x.cpu).sort((a, b) => a - b);
						const m = names.map((_, j) => xs.reduce((s, x) => s + x.split[j], 0) / xs.length);
						return {from: k, p50: r3(c[Math.floor(c.length / 2)]), p95: r3(c[Math.min(c.length - 1, Math.floor(c.length * 0.95))]), max: r3(c[c.length - 1]), split: Object.fromEntries(names.map((n, j) => [n, r3(m[j])]))};
					})
					.sort((a, b) => b.p95 - a.p95)
					.slice(0, 6);
				return {
					frames: rec.length,
					span: rec.length ? [r3(rec[0].t), r3(rec[rec.length - 1].t)] : null,
					cpu: {p50: r3(q(0.5)), p95: r3(q(0.95)), p99: r3(q(0.99)), max: r3(cpu[cpu.length - 1] || 0)},
					meanSplit: Object.fromEntries(names.map((n, k) => [n, r3(mean[k])])),
					worst,
					windows,
				};
			});
			console.log('bench: ' + JSON.stringify(b));
			if (args.benchOut) {
				const all = await target.evaluate(() => window.__bsr.bench);
				fs.writeFileSync(String(args.benchOut), JSON.stringify(all));
			}
		}
		await target.evaluate(() => {
			window.__bsr.frames = [];
			window.__bsr.player.set_profile(true);
		});
		await new Promise(r => setTimeout(r, SECS * 1000));
		const r = await target.evaluate(() => {
			const err = document.getElementById('error');
			const b = window.__bsr;
			if (err.style.display === 'flex') return {error: err.textContent, timing: b && b.timing};
			const f = b.frames;
			const med = a => a.slice().sort((x, y) => x - y)[Math.floor(a.length / 2)];
			const p = (a, q) => a.slice().sort((x, y) => x - y)[Math.min(a.length - 1, Math.floor(a.length * q))];
			const cpu = f.map(x => x.cpu);
			return {
				replay: b.replay,
				timing: b.timing,
				firstFrames: b.load && b.load.firstFrames ? b.load.firstFrames.slice(0, 12) : undefined,
				longFrames: b.events,
				envName: b.env,
				envLoad: b.envLoad,
				loadProfile: b.player ? JSON.parse(b.player.load_profile()) : null,
				// Player.setup_step slices: count, total ms and the longest [start ms, ms]
				setupSlices: b.load && b.load.loader.setupSlices ? (s => ({n: s.length, ms: Math.round(s.reduce((a, x) => a + x[1], 0)), longest: s.slice().sort((x, y) => y[1] - x[1]).slice(0, 6)}))(b.load.loader.setupSlices) : null,
				adapter: b.adapter,
				frames: f.length,
				songTime: f.length ? [f[0].t, f[f.length - 1].t] : null,
				dtMed: med(f.map(x => x.dt)),
				cpuMed: med(cpu),
				cpuP95: p(cpu, 0.95),
				cpuMax: Math.max(...cpu),
				uiMed: med(f.map(x => x.ui || 0)),
				uiP95: p(f.map(x => x.ui || 0), 0.95),
				uiMax: Math.max(...f.map(x => x.ui || 0)),
				status: b.player && b.load ? JSON.parse(b.player.status()) : null,
				songNow: b.song ? b.song.currentTime() : null,
				songDecodes: b.song && b.song.streamed ? b.song.streamed.decodes : null,
				split: JSON.parse(b.player.frame_profile()),
				// on the timing's clock: ms since the load started
				songSteps: b.song && b.song.streamed && b.song.streamed.steps ? Object.fromEntries(Object.entries(b.song.streamed.steps).map(([k, v]) => [k, Math.round(v - (b.timeBase || 0))])) : null,
				audio: b.song ? {state: b.song.context.state, duration: b.song.duration, loaded: b.song.loadedSeconds, streamed: !!b.song.streamed, buffer: !!b.song.buffer} : null,
			};
		});
		if (args.pause && !r.error) {
			r.pause = await target.evaluate(async () => {
				const s = window.__bsr.song;
				s.pause();
				const a = s.currentTime();
				await new Promise(r => setTimeout(r, 700));
				const b = s.currentTime();
				s.resume();
				await new Promise(r => setTimeout(r, 700));
				return {held: [a, b], resumed: s.currentTime()};
			});
		}
		console.log(JSON.stringify(r));
		if (args.script) {
			const run = require(path.resolve(String(args.script)));
			const result = await run(page, {player: target, args, log: (...a) => console.log(...a)});
			console.log('script: ' + JSON.stringify(result));
		}
		for (const xy of args.click ? String(args.click).split(';') : []) {
			const [x, y] = xy.split(',').map(Number);
			// the pointer moves there first: a moved mouse shows the controls (they hide while playing)
			await page.mouse.move(x - 5, y - 5);
			await page.mouse.move(x, y, {steps: 5});
			await new Promise(r => setTimeout(r, 700));
			await page.mouse.click(x, y);
			await new Promise(r => setTimeout(r, 300));
		}
		for (const combo of args.key ? String(args.key).split(';') : []) {
			const keys = combo.split('+');
			for (const k of keys) await page.keyboard.down(k);
			for (const k of keys.reverse()) await page.keyboard.up(k);
			await new Promise(r => setTimeout(r, 300));
		}
		if (args.mouse) {
			const [x, y] = String(args.mouse).split(',').map(Number);
			await page.mouse.move(x - 5, y - 5);
			await page.mouse.move(x, y, {steps: 5});
			await new Promise(r => setTimeout(r, 700));
		}
		if (args.wait) {
			const w = await target.waitForFunction(String(args.wait), {timeout: TIMEOUT, polling: 100});
			console.log('wait: ' + JSON.stringify(await w.jsonValue().catch(() => null)));
			await new Promise(r => setTimeout(r, 300));
		}
		if (args.shot) await page.screenshot({path: String(args.shot)});
	} catch (e) {
		errors.push('probe: ' + String((e && e.stack) || e).slice(0, 400));
		if (args.failEvalFile && page) {
			try {
				// a page whose main thread is stuck does not answer: 10 s at most
				const state = page.evaluate(fs.readFileSync(String(args.failEvalFile), 'utf8'));
				console.log('fail state: ' + JSON.stringify(await Promise.race([state, new Promise(r => setTimeout(() => r({error: 'no answer in 10 s'}), 10000))])));
			} catch (e2) {
				console.log('fail state: ' + JSON.stringify({error: String(e2).slice(0, 200)}));
			}
		}
	} finally {
		if (args.net) {
			const now = Date.now() - netStart;
			const open = [...requests.values()].filter(r => !r.done).map(r => `${now - r.at}ms ${r.status || '-'} ${r.bytes}B ${r.type} ${r.url.slice(0, 160)}${r.range ? ' [' + r.range + ']' : ''}`);
			const waited = [...requests.values()].filter(r => r.wait > 0).sort((a, b) => b.wait - a.wait);
			const waits = {over100: waited.filter(r => r.wait > 100).length, longest: waited.slice(0, 5).map(r => `${r.wait}ms ${r.type} ${r.url.slice(-80)}`)};
			console.log('net: ' + JSON.stringify({requests: requests.size, open, waits}));
		}
		if (http.length) console.log('http:', http.join(' || '));
		if (errors.length) console.log('errors:', errors.join(' || '));
		await browser.close();
		if (!args.profile) {
			try {
				fs.rmSync(PROFILE, {recursive: true, force: true, maxRetries: 5, retryDelay: 200});
			} catch (e) {}
		}
	}
})();
