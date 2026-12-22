// Steps for drive.mjs: idle proof, running frame times, sync GPU cost, budget demo, screenshot.
const OUT = process.env.OUT_DIR || '.';
const stats = (a) => {
  const s = [...a].sort((x, y) => x - y);
  const mean = s.reduce((p, c) => p + c, 0) / s.length;
  return { n: s.length, mean_ms: +mean.toFixed(2), p50_ms: +s[Math.floor(s.length * 0.5)].toFixed(2),
    p95_ms: +s[Math.min(s.length - 1, Math.floor(s.length * 0.95))].toFixed(2), max_ms: +s[s.length - 1].toFixed(2) };
};
const pairs = (flat) => { const iv = [], cpu = []; for (let i = 0; i < flat.length; i += 2) { iv.push(flat[i]); cpu.push(flat[i + 1]); } return { iv, cpu }; };

export default async (ev, shot, sleep) => {
  const r = {};
  // Only record whether the context is hardware backed; never the renderer string itself.
  r.hardware_webgl = await ev(`(() => { const c=document.createElement('canvas'); const gl=c.getContext('webgl2'); const e=gl.getExtension('WEBGL_debug_renderer_info'); return !/swiftshader|software|llvmpipe/i.test(gl.getParameter(e.UNMASKED_RENDERER_WEBGL)); })()`);
  r.budget_default = await ev('Array.from(api.budget_state())'); // [max_fps, skip_ms, auto_off, wanted]

  // 1. Idle proof: after init nothing runs. Count frames drawn and rAF calls over 5 s.
  const c0 = await ev('[...api.counters(), window.__rafCalls]');
  await sleep(5000);
  const c1 = await ev('[...api.counters(), window.__rafCalls]');
  r.idle_5s = { frames_drawn: c1[0] - c0[0], loop_raf_requests: c1[1] - c0[1], page_raf_calls: c1[2] - c0[2] };

  // 2. Running at the default budget (30 fps cap), effects on, 10 s of real rAF frames.
  const runLog = async (secs) => {
    await ev('api.take_frame_log()');
    await ev('api.set_running(true)');
    await sleep(secs * 1000);
    if (secs >= 10) await shot(`${OUT}/shot-running.png`);
    const log = pairs(await ev('Array.from(api.take_frame_log())'));
    await ev('api.set_running(false)');
    return { interval: stats(log.iv.slice(1)), cpu_submit: stats(log.cpu), fps: +(1000 / (log.iv.slice(1).reduce((a, b) => a + b, 0) / (log.iv.length - 1))).toFixed(1) };
  };
  r.running_default_cap30_effects_on = await runLog(10);

  // 3. Idle again after stopping: the loop must be gone.
  const d0 = await ev('[...api.counters(), window.__rafCalls]');
  await sleep(5000);
  const d1 = await ev('[...api.counters(), window.__rafCalls]');
  r.idle_5s_after_stop = { frames_drawn: d1[0] - d0[0], loop_raf_requests: d1[1] - d0[1], page_raf_calls: d1[2] - d0[2] };

  // 4. Uncapped (every vsync), effects on and off.
  await ev('api.set_budget(0, 1000000)');
  r.running_uncapped_effects_on = await runLog(10);
  await ev('api.set_effects(false)');
  r.running_uncapped_effects_off = await runLog(10);
  await ev('api.set_effects(true)');

  // 5. Synchronous GPU cost: frames back to back, each waits for the GPU. 10 s each.
  r.sync_cost_effects_on = stats(await ev('Array.from(api.bench(10, true))'));
  r.sync_cost_effects_off = stats(await ev('Array.from(api.bench(10, false))'));

  // 6. Budget demo: a threshold of 1 ms cannot be met, so effects switch off after 30 frames.
  await ev('api.set_budget(30, 1)');
  await ev('api.set_running(true)');
  await sleep(2500);
  r.budget_after_forced_miss = await ev('Array.from(api.budget_state())');
  await ev('api.set_running(false)');
  await ev('api.set_budget(30, 40)');
  await ev('api.set_effects(true)');
  return r;
};
