// The page's side of the Bombe background: loads the built scene once and passes the app's wishes
// on to it. Written by hand and kept small; the picture and its loop are Rust
// (crates/ui/bombe-scene). Everything lives in `window.camerataBombe`.
//
// Every call into the scene that draws goes through `guard`. What a drawing call throws passes
// through the scene without tidying it up, so the scene cannot be asked for anything after it: the
// run ends here, with the plain background.
window.camerataBombe = window.camerataBombe || (() => {
  let loaded = null; // the promise of the scene's functions
  let run = null; // the canvas being drawn on now: { settings, scene, canvas, frame, guard, end }

  // The canvas is drawn by the app in the same step that asks for the start, so it can be a
  // moment behind.
  const find = async (id) => {
    for (let tries = 0; tries < 100; tries += 1) {
      const canvas = document.getElementById(id);
      if (canvas) return canvas;
      await new Promise((later) => setTimeout(later, 20));
    }
    throw new Error('its canvas is not on the page');
  };

  // Takes back the frame that was asked for and gives the graphics memory of the canvas back.
  const release = ({ canvas, frame }) => {
    cancelAnimationFrame(frame);
    try {
      canvas?.getContext('webgl2')?.getExtension('WEBGL_lose_context')?.loseContext();
    } catch { /* what broke the drawing can break this too, and there is no more to do */ }
  };

  return {
    // `base64` is scene.wasm; `glue` returns the functions of scene.js.
    load(base64, glue) {
      if (!loaded) performance.mark('bombe-load');
      loaded = loaded || (async () => {
        const bytes = Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));
        const scene = glue();
        await scene({ module_or_path: bytes });
        return scene;
      })();
      loaded.catch(() => {}); // `start` says why
    },

    // Draws on the canvas `id` until `stop`. `report(what, why)` hears `drawn`, `hidden` or
    // `plain`, and `ended` last of all.
    async start(id, settings, report) {
      this.stop();
      const mine = { settings, scene: null, canvas: null, frame: 0 };
      const ended = new Promise((end) => { mine.end = end; });
      run = mine;
      const tell = (what, why) => {
        if (run !== mine) return;
        // How long the first picture took, for docs/TECHNICAL.md's measurements.
        if (what === 'drawn' && !performance.getEntriesByName('bombe-first-picture').length) {
          performance.measure('bombe-first-picture', 'bombe-load');
        }
        report(what, why);
        if (what === 'plain') {
          run = null;
          release(mine);
          mine.end();
        }
      };
      mine.guard = (draw) => {
        try {
          draw();
        } catch (error) {
          tell('plain', String(error));
        }
      };
      // The scene asks for its next frame, or takes that back.
      const frames = (wanted) => {
        cancelAnimationFrame(mine.frame);
        if (!wanted) return;
        mine.frame = requestAnimationFrame((now) => mine.guard(() => mine.scene.on_frame(now)));
      };
      try {
        const scene = await loaded;
        const canvas = await find(id);
        if (run === mine) {
          Object.assign(mine, { scene, canvas });
          mine.guard(() => scene.start(canvas, tell, frames, ...mine.settings));
        }
      } catch (error) {
        tell('plain', String(error));
      }
      await ended;
      report('ended', '');
    },

    apply(settings) {
      if (!run) return;
      run.settings = settings;
      const { scene, guard } = run;
      if (scene) guard(() => scene.apply(...settings));
    },

    stop() {
      if (!run) return;
      const ending = run;
      run = null;
      try {
        if (ending.scene) ending.scene.stop();
      } catch { /* released below all the same */ }
      release(ending);
      ending.end();
    },

    // One fixed frame, for pictures.
    hold(running) {
      if (!run || !run.scene) return;
      const { scene, guard } = run;
      guard(() => scene.hold_picture(running));
    },

    // For the tests and the measurements: the scene's own functions, or null before it is loaded.
    async scene() {
      return loaded;
    },
  };
})();
