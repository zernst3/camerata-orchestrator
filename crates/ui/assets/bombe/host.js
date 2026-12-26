// The page's side of the Bombe background: loads the built scene once and passes the app's wishes
// on to it. Written by hand and kept small; the picture and its loop are Rust
// (crates/ui/bombe-scene). Everything lives in `window.camerataBombe`.
window.camerataBombe = window.camerataBombe || (() => {
  let loaded = null; // the promise of the scene's functions
  let run = null; // the canvas being drawn on now: { settings, scene, end }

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
      const mine = { settings, scene: null, end: null };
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
          mine.end();
        }
      };
      try {
        const scene = await loaded;
        const canvas = await find(id);
        if (run === mine) {
          mine.scene = scene;
          scene.start(canvas, tell, ...mine.settings);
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
      if (run.scene) run.scene.apply(...settings);
    },

    stop() {
      if (!run) return;
      const { scene, end } = run;
      run = null;
      if (scene) scene.stop();
      end();
    },

    // One fixed frame, for pictures.
    hold(running) {
      if (run && run.scene) run.scene.hold_picture(running);
    },

    // For the tests and the measurements: the scene's own functions, or null before it is loaded.
    async scene() {
      return loaded;
    },
  };
})();
