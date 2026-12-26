#!/usr/bin/env node
// Measure what the Bombe background's 3D scene costs on this machine (#1176), in Google Chrome:
//
//   cargo run -p camerata-ui -- gallery target/gallery
//   node scripts/measure-bombe.mjs target/gallery/app/bombe-idle.html [seconds] > target/bombe.json
//
// Each of the six runs takes `seconds` (8 when left out). The numbers go to standard output as JSON,
// in milliseconds. `hardware: false` means Chrome drew without the graphics chip and the times say
// nothing about the app. The app itself draws in WebKit: docs/TECHNICAL.md ("The Bombe background")
// has the commands for that, for the graphics chip's use and for the start time.
//
// Needs Node 22 or newer and no package. CAMERATA_CHROME names another Chrome.
import { spawn } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

const [page, seconds = '8'] = process.argv.slice(2);
if (!page || !(Number(seconds) > 0)) {
  console.error('usage: node scripts/measure-bombe.mjs <gallery>/app/bombe-idle.html [seconds]');
  process.exit(2);
}
const chromePath = process.env.CAMERATA_CHROME
  || '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';
const profile = mkdtempSync(join(tmpdir(), 'bombe-measure-'));
const chrome = spawn(chromePath, [
  '--headless=new', '--remote-debugging-port=0', `--user-data-dir=${profile}`,
  '--window-size=1440,900', '--force-device-scale-factor=1', '--no-first-run',
  '--no-default-browser-check', '--disable-background-networking',
  '--disable-renderer-backgrounding', '--disable-features=MacAppCodeSignClone', 'about:blank',
], { stdio: ['ignore', 'ignore', 'pipe'] });

const stats = (all) => {
  const sorted = [...all].sort((a, b) => a - b);
  const at = (part) => sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * part))];
  const round = (x) => Math.round(x * 100) / 100;
  if (!sorted.length) return { frames: 0 };
  return {
    frames: sorted.length,
    mean: round(sorted.reduce((sum, x) => sum + x, 0) / sorted.length),
    half: round(at(0.5)), nineteen_in_twenty: round(at(0.95)), worst: round(sorted.at(-1)),
  };
};

async function measure() {
  const port = await new Promise((found, failed) => {
    let said = '';
    chrome.stderr.on('data', (text) => {
      said += text;
      const port = said.match(/DevTools listening on ws:\/\/[^:]+:(\d+)/);
      if (port) found(port[1]);
    });
    chrome.on('error', failed);
    chrome.on('exit', () => failed(new Error(`Chrome ended: ${said}`)));
  });
  const tabs = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
  const socket = new WebSocket(tabs.find((tab) => tab.type === 'page').webSocketDebuggerUrl);
  await new Promise((open) => { socket.onopen = open; });
  const waiting = new Map();
  socket.onmessage = ({ data }) => {
    const answer = JSON.parse(data);
    waiting.get(answer.id)?.(answer);
    waiting.delete(answer.id);
  };
  let calls = 0;
  const send = (method, params) => new Promise((done) => {
    waiting.set(calls += 1, done);
    socket.send(JSON.stringify({ id: calls, method, params }));
  });
  const js = async (expression) => {
    const { result, error } = await send('Runtime.evaluate',
      { expression, awaitPromise: true, returnByValue: true });
    if (error || result.exceptionDetails) {
      throw new Error(JSON.stringify(error || result.exceptionDetails));
    }
    return result.result.value;
  };

  await send('Page.navigate', { url: pathToFileURL(resolve(page)).href });
  const until = Date.now() + 30000;
  let picture;
  do {
    if (Date.now() > until) throw new Error(`the page's picture: ${picture}`);
    await new Promise((later) => setTimeout(later, 100));
    picture = await js('window.camerataPicture');
  } while (picture === undefined || picture === 'pending');
  if (picture !== 'drawn') throw new Error(`the page's picture: ${picture}`);

  // The gallery's page stays on its fixed frame; a canvas of its own lets the scene run.
  // The settings: running, drift, frames a second, effects off above, then today's colours.
  await js(`(async () => {
    window.colours = [0x1d3a6b, 0x21407a, 0xd4e7ff, 1];
    const canvas = document.querySelector('canvas').cloneNode();
    canvas.id = 'measured';
    document.querySelector('canvas').replaceWith(canvas);
    await new Promise((drawn, failed) => window.camerataBombe.start('measured',
      [false, false, 30, 40, ...colours], (what, why) => (what === 'drawn' ? drawn() : failed(why))));
    window.scene = await window.camerataBombe.scene();
    window.wait = (s) => new Promise((later) => setTimeout(later, s * 1000));
  })()`);
  const idle = () => js(`(async () => {
    const before = JSON.parse(scene.probe());
    await wait(${seconds});
    const after = JSON.parse(scene.probe());
    return { frames_drawn: after.framesDrawn - before.framesDrawn,
      frames_asked_for: after.framesRequested - before.framesRequested };
  })()`);
  const running = async (fps, effectsOffAbove) => {
    const { log, effects } = await js(`(async () => {
      scene.apply(true, true, ${fps}, ${effectsOffAbove}, ...colours);
      await wait(0.5);
      scene.take_frame_log();
      await wait(${seconds});
      const log = [...scene.take_frame_log()], { effects } = JSON.parse(scene.probe());
      scene.apply(false, false, 30, 40, ...colours);
      return { log, effects };
    })()`);
    return {
      between_frames: stats(log.filter((_, i) => i % 2 === 0)),
      drawing_calls: stats(log.filter((_, i) => i % 2 === 1)),
      effects_still_on: effects,
    };
  };
  const chip = (effects) => js(`[...scene.bench(${seconds}, ${effects})]`).then(stats);
  return {
    // Whether, never what: the name of the chip stays on the machine.
    hardware: await js(`(() => {
      const gl = document.createElement('canvas').getContext('webgl2');
      const info = gl.getExtension('WEBGL_debug_renderer_info');
      return !!info && !/swiftshader|software|llvmpipe/i.test(gl.getParameter(info.UNMASKED_RENDERER_WEBGL));
    })()`),
    size: await js('(({ width, height }) => [width, height])(JSON.parse(scene.probe()))'),
    first_picture: await js(
      "Math.round(performance.getEntriesByName('bombe-first-picture')[0].duration)"),
    idle: await idle(),
    running: await running(30, 40),
    idle_again: await idle(),
    running_60_frames_a_second: await running(60, 1000),
    whole_frame_with_effects: await chip(true),
    whole_frame_without_effects: await chip(false),
  };
}

try {
  console.log(JSON.stringify(await measure(), null, 2));
} catch (error) {
  console.error(`measure-bombe: ${error.message}`);
  process.exitCode = 1;
} finally {
  chrome.removeAllListeners('exit');
  const gone = new Promise((exit) => { chrome.once('exit', exit); });
  if (chrome.exitCode === null) { chrome.kill(); await gone; }
  rmSync(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
  process.exit();
}
