"""Long main-thread tasks of a Chrome trace (tools/probe.js --trace): python tools/longtasks.py trace.json [min ms]

Per task over the threshold: its start (ms from the first navigation event), duration, and its longest JS calls
(function name and script).
"""
import json
import sys
from collections import defaultdict


def main():
    path = sys.argv[1]
    min_ms = float(sys.argv[2]) if len(sys.argv) > 2 else 50.0
    data = json.load(open(path, encoding='utf-8'))
    events = data['traceEvents'] if isinstance(data, dict) else data
    # the main thread: most FunctionCall time
    calls = defaultdict(float)
    for e in events:
        if e.get('name') == 'FunctionCall' and e.get('ph') == 'X':
            calls[(e['pid'], e['tid'])] += e.get('dur', 0)
    if not calls:
        print('no FunctionCall events')
        return
    main_thread = max(calls, key=calls.get)
    on_main = [e for e in events if (e.get('pid'), e.get('tid')) == main_thread and e.get('ph') == 'X']
    nav = [e['ts'] for e in events if e.get('name') in ('navigationStart', 'NavigationTiming', 'TracingStartedInBrowser')]
    t0 = min(nav) if nav else min(e['ts'] for e in on_main)
    tasks = sorted((e for e in on_main if e.get('name') == 'RunTask' and e.get('dur', 0) >= min_ms * 1000), key=lambda e: e['ts'])
    inner_names = {'FunctionCall', 'TimerFire', 'FireAnimationFrame', 'EventDispatch', 'v8.callFunction', 'RunMicrotasks', 'GPUTask', 'ParseHTML', 'EvaluateScript', 'v8.compileModule', 'v8.wasm.compileLazy', 'v8.wasm.tierUp'}
    for task in tasks:
        start, end = task['ts'], task['ts'] + task['dur']
        inner = [e for e in on_main if start <= e['ts'] < end and e is not task and e.get('name') in inner_names and e.get('dur', 0) >= 1000]
        print(f"task at {(start - t0) / 1000:8.0f} ms: {task['dur'] / 1000:7.1f} ms")
        for e in sorted(inner, key=lambda e: -e['dur'])[:6]:
            d = e.get('args', {}).get('data', {}) or {}
            what = d.get('functionName') or d.get('type') or ''
            url = (d.get('url') or '').rsplit('/', 1)[-1]
            print(f"    {e['name']:<20} {e['dur'] / 1000:7.1f} ms  {what} {url}")


if __name__ == '__main__':
    main()
