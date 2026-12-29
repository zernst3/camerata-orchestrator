//! The global stylesheet. Kept as one string so the whole look — palette, type
//! scale, spacing, motion — lives in a single, reviewable place.
//!
//! Theme: "Bletchley industrial amber" — dark near-black ground, warm amber
//! accent, Courier Prime monospace titling, Inter sans body.

pub const GLOBAL_CSS: &str = r#"
:root {
  /* ── Movement between screens (E2). A theme may change these. ───────── */
  --nav-time:   .18s;
  --nav-curve:  cubic-bezier(.2,.7,.3,1);
  --nav-shift:  28px;
  --nav-rise:   10px;

  /* ── Bletchley industrial amber palette ─────────────────────────────── */
  /* Text hierarchy */
  --ink:        #f1ede9;   /* --text-main  : warm near-white on dark ground */
  --ink-soft:   #c2b7ad;   /* --text-muted : secondary / labels */
  --ink-faint:  #8c8075;   /* --text-faint : tertiary / hints */
  /* Alias used by several "muted hint" rules (SOC-2 lens, tier-map hints, info-icon).
     Without this every one of those renders full --ink (illegible on the dark ground). */
  --ink-2:      var(--ink-soft);

  /* Ground surfaces — dark, slightly warm */
  --paper:      #1a1816;   /* deepest background layer */
  --surface:    rgba(26,24,22, var(--opacity-high)); /* raised cards (glassmorphic) */
  --line:       #2e2a25;   /* --glass-border : hairline borders */
  --line-soft:  #252220;   /* softer inner dividers */

  /* Accent: industrial amber */
  --accent:     #ca8a04;   /* --primary : amber gold */
  --accent-ink: #b07803;   /* darker amber for text / hover */
  --accent-wash:rgba(202,138,4, 0.12); /* faint amber fill */

  /* Semantic signals */
  --good:       #16a34a;   /* --success */
  --warning-color: #ea580c; /* --warning / --cyan (both map to burnt orange) */
  --danger-color:  #dc2626; /* --danger */

  /* Opacity tiers for glassmorphic layering */
  --opacity-high: 0.78;    /* main cards, warning banners */
  --opacity-mid:  0.72;    /* sidebars, dropdown/modal overlays */
  --opacity-low:  0.65;    /* inner nested panels, detail boxes */

  /* Glass system */
  --glass-bg:     rgba(26,24,22, var(--opacity-high));
  --glass-border: #2e2a25;
  --glass-shadow: 0 15px 40px rgba(0,0,0,0.75), inset 0 2px 0 rgba(255,255,255,0.05);

  /* Enterprise-sharp corners (Linear/Vercel/Stripe register), not consumer-round. */
  --r-lg: 12px;
  --r-md: 8px;
  --r-sm: 5px;

  --shadow-card: 0 1px 2px rgba(0,0,0,.18), 0 10px 30px rgba(0,0,0,.28);
  --shadow-pop:  var(--glass-shadow);

  /* Slow, reassuring easing. Nothing snaps. */
  --ease: cubic-bezier(.22,.61,.36,1);

  /* Bombe overlay opacity — TWEAK HERE (lower = bombe more visible) */
  --bombe-overlay-idle-alpha: 0.28;   /* idle:    0.82 was too dark; lower = bombe peeks through more */
  --bombe-overlay-run-alpha:  0.10;   /* running: 0.48 was too dark; lower = bombe glows through clearly */

  /* Page tint — the SINGLE translucent dark layer in front of the Bombe. One value
     for ALL pages' main content (no double-stacking) so no page reads denser/clearer
     than another. Side panels use the denser --rail-tint. NOT the bombe overlay (above). */
  --page-tint: rgba(20,18,17,0.66);   /* main content tint over the Bombe — one per page, never stacked */
  --rail-tint: rgba(20,18,17,0.92);   /* denser side-panel tint (rail / inspector / govdev nav) */

  /* chorale table palette → mapped onto the Bletchley amber scheme so the
     grouped tables read as part of the same dark-industrial surface.
     (chorale exposes these as overridable CSS variables.) */
  --chorale-accent:            var(--accent);
  --chorale-accent-contrast:   #1a1816;
  /* tables use SLIGHTLY TRANSLUCENT dark so the bombe peeks through while cells stay readable.
     Input bg and popovers stay solid for readability / no see-through dropdowns. */
  --chorale-surface:           rgba(22,19,15,0.86);
  --chorale-text:              var(--ink);
  --chorale-text-muted:        var(--ink-soft);
  --chorale-text-subtle:       var(--ink-faint);
  --chorale-text-disabled:     var(--ink-faint);
  --chorale-border:            var(--line);
  --chorale-divider:           var(--line);
  --chorale-separator-color:   var(--line);
  --chorale-header-bg:         rgba(16,13,11,0.9);
  --chorale-group-header-bg:   var(--accent-wash);
  --chorale-group-header-border: var(--line);
  --chorale-toolbar-bg:        rgba(22,19,15,0.86);
  --chorale-input-bg:          #0e0c0b;
  --chorale-input-border:      var(--line);
  --chorale-button-bg:         #1f1b17;
  --chorale-button-disabled-bg: var(--line-soft);
  --chorale-popover-bg:        #16130f;
  --chorale-popover-shadow:    0 15px 40px rgba(0,0,0,0.7);
  --chorale-frozen-divider-shadow: 3px 0 4px -2px rgba(0,0,0,0.5);
  --chorale-range-bg:          var(--accent-wash);
  --chorale-active-cell-outline: var(--accent);
  --chorale-row-selected-divider: var(--accent);
  --chorale-error:             #f87171;
  /* badges — chorale falls back to LIGHT pills if these are unset (the white state badges) */
  --chorale-badge-default-bg:  rgba(255,255,255,0.06);
  --chorale-badge-default-text: var(--ink-soft);
  --chorale-badge-gray-bg:     rgba(140,128,117,0.15);
  --chorale-badge-gray-text:   var(--ink-soft);
  --chorale-badge-green-bg:    rgba(22,163,74,0.18);
  --chorale-badge-green-text:  #4ade80;
  --chorale-badge-red-bg:      rgba(220,38,38,0.18);
  --chorale-badge-red-text:    #f87171;
  --chorale-badge-yellow-bg:   rgba(202,138,4,0.20);
  --chorale-badge-yellow-text: #fbbf24;
}

* { box-sizing: border-box; }

/* Metric fallback for machines without Inter (the Linux test image and many
   Linux desktops carry only DejaVu Sans, which sets about 4 to 12 percent wider).
   DejaVu is scaled to Inter's widths so the review tables keep their columns and
   headers whole. A machine with Inter never reaches these faces. */
@font-face {
  font-family: "Camerata Sans Fallback";
  src: local("DejaVu Sans");
  font-weight: 100 549;
  size-adjust: 92%;
}
@font-face {
  font-family: "Camerata Sans Fallback";
  src: local("DejaVu Sans Bold");
  font-weight: 550 900;
  size-adjust: 86%;
}

html, body {
  margin: 0;
  padding: 0;
  height: 100%;
  /* The window itself never scrolls — the app fills the viewport exactly and
     scrolling happens inside the content panes (e.g. .cockpit-scroll). This kills
     the persistent ~95%-height page scrollbar. */
  overflow: hidden;
  /* Bletchley: deep near-black radial gradient — darkest at the edges,
     slightly lighter anthracite at the center. */
  background: radial-gradient(circle at center, #242220 0%, #121110 100%);
  color: var(--ink);
  /* Sans body: Inter; title + mono: Courier Prime (industrial monospace). */
  font-family: "Inter", "Camerata Sans Fallback", system-ui, -apple-system,
               BlinkMacSystemFont, "Segoe UI", Roboto, Helvetica, Arial, sans-serif;
  -webkit-font-smoothing: antialiased;
  text-rendering: optimizeLegibility;
  line-height: 1.5;            /* let the body breathe */
  font-feature-settings: "cv11", "ss01";
}

/* Typography is the #1 "designed vs default" tell: give headings tighter tracking + a clear
   weight step over body, so type does work instead of sitting at system defaults. */
.h1, .entity-name, .scan-section-h, .scan-stack-repo, .pg-card-name, .onboard-step-h,
.rule-modal-title, .chat-title, .pg-title, .rules-title {
  letter-spacing: -.017em;
  font-weight: 700;
}
.h1 { font-weight: 760; }

.app-root {
  height: 100vh;
  overflow: hidden;
  display: flex;
  flex-direction: column;
  align-items: center;
}

/* ---- progress rail ---------------------------------------------------- */
.rail {
  width: 100%;
  display: flex;
  justify-content: center;
  padding: 26px 0 6px;
}
.rail-inner {
  display: flex;
  gap: 40px;
  align-items: center;
}
.rail-step {
  display: flex;
  align-items: center;
  gap: 9px;
  opacity: .45;
  transition: opacity .6s var(--ease);
}
.rail-step.active { opacity: 1; }
.rail-step.done   { opacity: .8; }
.rail-dot {
  width: 8px; height: 8px;
  border-radius: 50%;
  background: var(--ink-faint);
  transition: background .6s var(--ease), transform .6s var(--ease);
}
.rail-step.active .rail-dot { background: var(--accent); transform: scale(1.35); }
.rail-step.done   .rail-dot { background: var(--good); }
.rail-label {
  font-size: 12.5px;
  letter-spacing: .02em;
  color: var(--ink-soft);
}
.rail-step.active .rail-label { color: var(--ink); }

/* ---- stage / page shell ---------------------------------------------- */
.stage {
  width: 100%;
  display: flex;
  justify-content: center;
  flex: 1;
}
.page {
  width: 100%;
  max-width: 720px;
  padding: 40px 32px 88px;
  animation: rise .7s var(--ease) both;
}
.page-wide { max-width: 90%; width: 90%; }

/* Page/content ENTRANCE animations are disabled for now. They introduced an inconsistent page-
   navigation "pop" (some views animated on mount via `.page { animation: rise }`, others didn't,
   so navigating to/from the Rules page flashed a transient dark layer as the content faded in).
   These four keyframes are kept as NO-OPS — every `animation: rise/fade/slideIn/pop` call site
   stays valid and simply renders instantly. Re-enable later by restoring the from/to states.
   Continuous/functional animations (spinners, the Bombe machine, toasts, LEDs, pulses) are NOT
   affected. (Bonus: a no-op `rise` also has no transform, so it can't make `.page` a containing
   block for fixed-position modals — preserving the modal viewport-centering fix.) */
@keyframes rise {
  from { opacity: 1; }
  to   { opacity: 1; }
}
@keyframes fade {
  from { opacity: 1; }
  to   { opacity: 1; }
}
@keyframes slideIn {
  from { opacity: 1; }
  to   { opacity: 1; }
}

/* ---- type ------------------------------------------------------------- */
.eyebrow {
  font-size: 12.5px;
  letter-spacing: .14em;
  text-transform: uppercase;
  color: var(--accent-ink);
  font-weight: 600;
  margin: 0 0 14px;
}
.h1 {
  font-size: 34px;
  line-height: 1.14;
  letter-spacing: -.02em;
  font-weight: 640;
  margin: 0 0 12px;
}
.lede {
  font-size: 17.5px;
  line-height: 1.6;
  color: var(--ink-soft);
  margin: 0 0 30px;
  max-width: 58ch;
}
.section-label {
  font-size: 14px;
  font-weight: 600;
  color: var(--ink);
  margin: 0 0 4px;
}
.section-hint {
  font-size: 14px;
  color: var(--ink-faint);
  margin: 0 0 16px;
}

/* ---- form bits -------------------------------------------------------- */
.field { margin-bottom: 30px; animation: slideIn .6s var(--ease) both; }
.input, .textarea {
  width: 100%;
  font: inherit;
  font-size: 16px;
  color: var(--ink);
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: var(--r-md);
  padding: 14px 16px;
  outline: none;
  transition: border-color .3s var(--ease), box-shadow .3s var(--ease);
}
.input:focus, .textarea:focus {
  border-color: var(--accent);
  box-shadow: 0 0 0 4px var(--accent-wash);
}
.textarea { resize: vertical; min-height: 96px; line-height: 1.55; }
.input::placeholder, .textarea::placeholder { color: var(--ink-faint); }

/* card — the rounded surface used for entities, plan nodes, etc. */
.card {
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: var(--r-md);
  padding: 20px 22px;
  box-shadow: var(--shadow-card);
}
.card + .card { margin-top: 16px; }

.entity-head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  margin-bottom: 14px;
}
.entity-name { font-size: 18px; font-weight: 620; letter-spacing: -.01em; }
.entity-kicker { font-size: 13px; color: var(--ink-faint); }

.field-row {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 9px 0;
  border-top: 1px solid var(--line-soft);
}
.field-name { font-size: 15px; flex: 1; }
.type-glyph {
  width: 26px; height: 26px;
  border-radius: 8px;
  background: var(--paper);
  border: 1px solid var(--line);
  display: inline-flex; align-items: center; justify-content: center;
  font-size: 12px; font-weight: 600; color: var(--ink-soft);
}
.type-label { font-size: 13.5px; color: var(--ink-soft); min-width: 150px; }

/* chips — quick replies + feature tags */
.chips { display: flex; flex-wrap: wrap; gap: 8px; }
.chip {
  font: inherit;
  font-size: 14px;
  color: var(--ink);
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: 999px;
  padding: 8px 15px;
  cursor: pointer;
  transition: all .25s var(--ease);
}
.chip:hover { border-color: var(--accent); color: var(--accent-ink); transform: translateY(-1px); }
.chip:active { transform: translateY(0); }
.chip.tag { cursor: default; background: var(--paper); color: var(--ink-soft); font-size: 13px; padding: 5px 12px; }
.chip.tag:hover { transform: none; border-color: var(--line); color: var(--ink-soft); }

/* ---- buttons ---------------------------------------------------------- */
.actions {
  margin-top: 40px;
  display: flex;
  align-items: center;
  gap: 16px;
}
.btn-primary {
  font: inherit;
  font-size: 16px;
  font-weight: 580;
  color: #fff;
  background: var(--accent);
  border: none;
  border-radius: 999px;
  padding: 14px 28px;
  cursor: pointer;
  box-shadow: 0 6px 18px rgba(200,105,74,.28);
  transition: transform .25s var(--ease), box-shadow .25s var(--ease), background .25s var(--ease);
}
.btn-primary:hover { background: var(--accent-ink); transform: translateY(-1px); box-shadow: 0 10px 26px rgba(200,105,74,.34); }
.btn-primary:active { transform: translateY(0); }
.btn-quiet {
  font: inherit;
  font-size: 15px;
  color: var(--ink-soft);
  background: transparent;
  border: none;
  cursor: pointer;
  padding: 12px 6px;
  transition: color .25s var(--ease);
}
.btn-quiet:hover { color: var(--ink); }

/* ---- build guard: the app and its server come from different builds ---- */
.build-guard-wait { padding: 48px; color: var(--ink-soft); }
.build-guard-mismatch { max-width: 640px; margin: 12vh auto 0; position: relative; z-index: 2; }
.build-guard-command {
  font-family: "Courier Prime", ui-monospace, monospace;
  background: var(--accent-wash);
  border-radius: var(--r-md);
  padding: 12px 16px;
  margin: 12px 0 24px;
  overflow-x: auto;
}

/* ---- clarify (hero) --------------------------------------------------- */
.clarify {
  width: 100%;
  max-width: 640px;
  padding: 32px 28px 80px;
  margin: 0 auto;
}
.still {
  display: inline-flex;
  align-items: center;
  gap: 9px;
  font-size: 13px;
  color: var(--ink-soft);
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: 999px;
  padding: 7px 14px;
  margin-bottom: 28px;
}
.still-pips { display: inline-flex; gap: 5px; }
.still-pip { width: 7px; height: 7px; border-radius: 50%; background: var(--accent); transition: background .5s var(--ease); }
.still-pip.gone { background: var(--line); }

.transcript { display: flex; flex-direction: column; gap: 18px; }

.bubble { animation: slideIn .55s var(--ease) both; }
.bubble-eng {
  max-width: 90%;
}
.who {
  display: flex; align-items: center; gap: 9px;
  font-size: 12.5px; color: var(--ink-faint); margin-bottom: 7px;
}
.who-avatar {
  width: 22px; height: 22px; border-radius: 50%;
  background: var(--accent-wash); color: var(--accent-ink);
  display: inline-flex; align-items: center; justify-content: center;
  font-size: 11px; font-weight: 700;
}
.q-text {
  font-size: 19px; line-height: 1.45; letter-spacing: -.01em; color: var(--ink);
  margin: 0 0 8px;
}
.q-reason {
  font-size: 14.5px; line-height: 1.55; color: var(--ink-soft);
  margin: 0 0 16px; padding-left: 13px; border-left: 2px solid var(--accent-wash);
}
.bubble-user {
  align-self: flex-end;
  max-width: 78%;
}
.answer {
  background: var(--accent);
  color: #fff;
  border-radius: 18px 18px 6px 18px;
  padding: 11px 17px;
  font-size: 15.5px;
  line-height: 1.45;
  box-shadow: 0 6px 16px rgba(200,105,74,.22);
}

/* the input dock at the bottom of the conversation */
.dock { margin-top: 26px; }
.dock-chips { margin-bottom: 12px; }
.dock-row {
  display: flex; gap: 10px; align-items: flex-end;
}
.dock-input {
  flex: 1;
  font: inherit; font-size: 15.5px; color: var(--ink);
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: 16px;
  padding: 13px 16px;
  outline: none;
  transition: border-color .3s var(--ease), box-shadow .3s var(--ease);
}
.dock-input:focus { border-color: var(--accent); box-shadow: 0 0 0 4px var(--accent-wash); }
.dock-send {
  font: inherit; font-size: 15px; font-weight: 560; color: #fff;
  background: var(--accent); border: none; border-radius: 14px;
  padding: 13px 20px; cursor: pointer;
  transition: background .25s var(--ease), transform .2s var(--ease);
}
.dock-send:hover { background: var(--accent-ink); transform: translateY(-1px); }

/* the "Refining the plan…" beat between turns */
.refining {
  display: flex; align-items: center; gap: 11px;
  color: var(--ink-soft); font-size: 14.5px;
  padding: 8px 2px; animation: fade .4s var(--ease) both;
}
.dots { display: inline-flex; gap: 5px; }
.dots i {
  width: 6px; height: 6px; border-radius: 50%; background: var(--accent);
  display: inline-block; animation: pulse 1.3s var(--ease) infinite;
}
.dots i:nth-child(2) { animation-delay: .18s; }
.dots i:nth-child(3) { animation-delay: .36s; }
@keyframes pulse {
  0%, 100% { opacity: .25; transform: translateY(0); }
  40%      { opacity: 1;   transform: translateY(-3px); }
}

/* ---- plan reveal ------------------------------------------------------ */
.plan { animation: rise .8s var(--ease) both; }
.plan-prose {
  font-size: 18px; line-height: 1.65; color: var(--ink);
  margin: 0 0 30px;
}
.plan-map { display: flex; flex-direction: column; gap: 14px; margin-bottom: 8px; }
.plan-node {
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: var(--r-md);
  padding: 18px 20px;
  box-shadow: var(--shadow-card);
  animation: slideIn .6s var(--ease) both;
}
.plan-node-head { display: flex; align-items: center; gap: 11px; margin-bottom: 12px; }
.plan-node-name { font-size: 17px; font-weight: 620; }
.plan-node-glyph {
  width: 30px; height: 30px; border-radius: 9px;
  background: var(--accent-wash); color: var(--accent-ink);
  display: inline-flex; align-items: center; justify-content: center;
  font-size: 14px; font-weight: 700;
}
.plan-actions { display: flex; flex-wrap: wrap; gap: 7px; margin-bottom: 10px; }
.action-pill {
  font-size: 13px; color: var(--ink-soft);
  background: var(--paper); border: 1px solid var(--line);
  border-radius: 7px; padding: 4px 10px;
}
.plan-note {
  display: flex; align-items: center; gap: 8px;
  font-size: 13.5px; color: var(--accent-ink);
}
.plan-note::before { content: "✓"; color: var(--good); font-weight: 700; }

/* ---- build narrative -------------------------------------------------- */
.build { max-width: 560px; margin: 0 auto; padding-top: 8px; }
.build-list { display: flex; flex-direction: column; gap: 4px; margin-top: 8px; }
.build-stage {
  display: flex; align-items: center; gap: 16px;
  padding: 16px 4px;
  border-bottom: 1px solid var(--line-soft);
  transition: opacity .6s var(--ease);
}
.build-stage.pending { opacity: .32; }
.build-stage.active  { opacity: 1; }
.build-stage.done    { opacity: .7; }
.stage-mark {
  width: 26px; height: 26px; border-radius: 50%;
  display: inline-flex; align-items: center; justify-content: center;
  flex: 0 0 auto;
  border: 1.5px solid var(--line);
  transition: all .5s var(--ease);
}
.build-stage.done .stage-mark {
  background: var(--good); border-color: var(--good); color: #fff;
  animation: pop .5s var(--ease) both;
}
.build-stage.active .stage-mark { border-color: var(--accent); }
/* Disabled for now (see the entrance-animation note above): no-op so `animation: pop` call
   sites render instantly. Restore the scale/opacity frames to re-enable. */
@keyframes pop {
  from { transform: none; opacity: 1; }
  to   { transform: none; opacity: 1; }
}
/* the active spinner: a slow, calm ring */
.spinner {
  width: 15px; height: 15px; border-radius: 50%;
  border: 2px solid var(--accent-wash);
  border-top-color: var(--accent);
  animation: spin 1s linear infinite;
}
@keyframes spin { to { transform: rotate(360deg); } }
.stage-text { font-size: 16.5px; color: var(--ink); }
.build-stage.pending .stage-text { color: var(--ink-soft); }
.build-caption { font-size: 14.5px; color: var(--ink-faint); margin-top: 22px; }

/* ---- live ------------------------------------------------------------- */
.live { max-width: 600px; margin: 0 auto; text-align: center; padding-top: 24px; }
.live-badge {
  width: 76px; height: 76px; border-radius: 50%;
  background: var(--good); color: #fff;
  display: inline-flex; align-items: center; justify-content: center;
  font-size: 34px; margin: 0 auto 26px;
  box-shadow: 0 12px 34px rgba(92,138,92,.32);
  animation: pop .6s var(--ease) both;
}
.live-url {
  display: inline-flex; align-items: center; gap: 10px;
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: 14px;
  padding: 14px 20px;
  font-size: 16px; color: var(--ink);
  box-shadow: var(--shadow-card);
  margin: 8px 0 6px;
}
.live-url .lock { color: var(--good); font-size: 14px; }
.live-own { font-size: 14px; color: var(--ink-faint); margin: 0 0 32px; }
.live-actions { display: flex; flex-direction: column; align-items: center; gap: 14px; }

/* ---- clarify: confidence header -------------------------------------- */
.conf {
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: var(--r-md);
  padding: 16px 18px;
  margin-bottom: 30px;
  box-shadow: var(--shadow-card);
  animation: fade .6s var(--ease) both;
}
.conf-top {
  display: flex; align-items: baseline; justify-content: space-between;
  margin-bottom: 11px;
}
.conf-read { font-size: 15px; font-weight: 600; color: var(--ink); }
.conf-count { font-size: 13px; color: var(--ink-faint); }
.conf-bar {
  height: 7px; border-radius: 999px;
  background: var(--line); overflow: hidden;
}
.conf-fill {
  height: 100%; border-radius: 999px;
  background: linear-gradient(90deg, var(--accent), var(--accent-ink));
  /* The climb is the feature — make it visibly, calmly grow. */
  transition: width .9s var(--ease);
}
.conf-meta {
  display: flex; align-items: baseline; justify-content: space-between;
  margin-top: 9px;
}
.conf-pct { font-size: 13.5px; font-weight: 600; color: var(--accent-ink); }
.conf-note { font-size: 12.5px; color: var(--ink-faint); }

/* ---- clarify: the product-level suggestion (warmer than a question) -- */
.bubble-eng.suggestion {
  background: var(--accent-wash);
  border: 1px solid #efd9d0;
  border-radius: var(--r-md);
  padding: 18px 20px;
  max-width: 96%;
}
.suggestion-flag {
  display: inline-block;
  font-size: 11.5px; letter-spacing: .08em; text-transform: uppercase;
  font-weight: 700; color: var(--accent-ink);
  background: var(--surface); border: 1px solid rgba(202,138,4,0.30);
  border-radius: 999px; padding: 4px 11px; margin-bottom: 12px;
}

/* the always-available bypass under the dock */
.bypass-row { margin-top: 16px; text-align: center; }
.bypass-row .btn-quiet {
  font-size: 14px; color: var(--ink-faint);
  border: 1px dashed var(--line); border-radius: 999px; padding: 9px 18px;
}
.bypass-row .btn-quiet:hover { color: var(--accent-ink); border-color: var(--accent); }

/* ---- build: the mid-build question ----------------------------------- */
.midq {
  margin-top: 26px;
  background: var(--surface);
  border: 1px solid var(--line);
  border-left: 3px solid var(--accent);
  border-radius: var(--r-md);
  padding: 20px 22px;
  box-shadow: var(--shadow-pop);
  animation: rise .55s var(--ease) both;
}
.midq .q-text { font-size: 17.5px; margin-bottom: 6px; }
.midq .dock-chips { margin-top: 14px; }
.midq .dock-row { margin-top: 12px; }
.midq.settled {
  display: flex; align-items: center; gap: 14px;
  border-left-color: var(--good);
}
.midq-answer {
  font-size: 15.5px; font-weight: 560; color: var(--ink);
  background: var(--accent-wash); color: var(--accent-ink);
  border-radius: 999px; padding: 8px 16px;
}
.midq-resume { font-size: 14px; color: var(--ink-soft); }

/* ---- QA: split preview + checklist ----------------------------------- */
.qa-grid {
  display: grid;
  grid-template-columns: minmax(280px, 340px) 1fr;
  gap: 44px;
  align-items: start;
  margin-top: 10px;
}
.qa-preview { display: flex; flex-direction: column; align-items: center; gap: 14px; }

/* a small, believable phone frame holding the generated app */
.phone {
  width: 300px;
  background: #15140f;
  border-radius: 36px;
  padding: 10px;
  box-shadow: var(--shadow-pop);
  position: relative;
}
.phone-notch {
  position: absolute; top: 16px; left: 50%; transform: translateX(-50%);
  width: 86px; height: 6px; border-radius: 999px; background: #2c2a24; z-index: 2;
}
.phone-screen {
  background: var(--paper);
  border-radius: 28px;
  overflow: hidden;
  height: 540px;
  display: flex; flex-direction: column;
}
.app-bar {
  display: flex; align-items: center; justify-content: space-between;
  padding: 30px 18px 14px;
  background: var(--surface);
  border-bottom: 1px solid var(--line);
}
.app-bar-title { font-size: 16px; font-weight: 680; letter-spacing: -.01em; }
.app-bar-dot { width: 26px; height: 26px; border-radius: 50%; background: var(--accent-wash); }
.app-body { padding: 16px 14px; overflow-y: auto; flex: 1; }
.app-h { font-size: 13px; font-weight: 600; color: var(--ink-faint); text-transform: uppercase; letter-spacing: .08em; margin: 0 0 12px; }
.app-card {
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: var(--r-sm);
  padding: 13px 14px;
  margin-bottom: 11px;
  box-shadow: var(--shadow-card);
  animation: slideIn .5s var(--ease) both;
}
.app-card-top { display: flex; align-items: baseline; justify-content: space-between; margin-bottom: 5px; }
.app-card-title { font-size: 14.5px; font-weight: 600; }
.app-card-price { font-size: 14px; color: var(--accent-ink); font-weight: 620; }
.app-card-meta { font-size: 12.5px; color: var(--ink-soft); display: flex; gap: 7px; align-items: center; margin-bottom: 11px; }
.app-card-meta .dotsep { color: var(--ink-faint); }
.app-cta {
  font: inherit; font-size: 13.5px; font-weight: 560; color: #fff;
  background: var(--accent); border: none; border-radius: 9px;
  padding: 9px 14px; width: 100%; cursor: pointer;
  transition: background .25s var(--ease);
}
.app-cta:hover { background: var(--accent-ink); }
.app-cta.waitlist { background: var(--surface); color: var(--accent-ink); border: 1px solid var(--accent); }
.qa-draft-tag { font-size: 13px; color: var(--ink-faint); text-align: center; margin: 0; }

.qa-side { padding-top: 4px; }
.qa-checks { display: flex; flex-direction: column; gap: 10px; margin: 6px 0 14px; }
.qa-check {
  display: flex; align-items: center; gap: 13px;
  font: inherit; font-size: 15.5px; color: var(--ink); text-align: left;
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: var(--r-sm);
  padding: 13px 15px; cursor: pointer; width: 100%;
  transition: all .25s var(--ease);
}
.qa-check:hover { border-color: var(--accent); transform: translateY(-1px); }
.qa-check.on { background: rgba(22,163,74,0.12); border-color: rgba(22,163,74,0.35); }
.qa-tick {
  flex: 0 0 auto;
  width: 22px; height: 22px; border-radius: 7px;
  border: 1.5px solid var(--line);
  display: inline-flex; align-items: center; justify-content: center;
  font-size: 13px; color: #fff;
  transition: all .25s var(--ease);
}
.qa-check.on .qa-tick { background: var(--good); border-color: var(--good); }
.qa-check-text { line-height: 1.4; }
.qa-progress { font-size: 13.5px; color: var(--ink-faint); margin: 0; }

/* ---- bug form -------------------------------------------------------- */
.bug-field { margin-bottom: 24px; }
.bug-field .section-hint { margin-bottom: 9px; }
.bug-gate { font-size: 13.5px; color: var(--ink-faint); margin-top: 16px; }
.btn-primary:disabled {
  background: var(--line); color: var(--ink-faint);
  box-shadow: none; cursor: not-allowed; transform: none;
}
.btn-primary:disabled:hover { background: var(--line); transform: none; box-shadow: none; }

/* ---- live: publishing beat ------------------------------------------- */
.publishing { padding-top: 40px; animation: fade .5s var(--ease) both; }
.publishing .h1 { margin-top: 22px; }
.spinner.big {
  width: 38px; height: 38px; border-width: 3px;
  margin: 0 auto;
}

/* ── Stories panel (the editable source of truth on the refinement screen) ── */
.stories-panel {
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: var(--r-md);
  padding: 18px 20px;
  margin-bottom: 28px;
  box-shadow: var(--shadow-card);
}
.stories-head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 12px;
}
.stories-status {
  font-size: 12px;
  color: var(--ink-faint);
  white-space: nowrap;
}
.stories-list { margin-top: 14px; }
.story-card {
  background: var(--paper);
  border: 1px solid var(--line);
  border-radius: var(--r-sm);
  padding: 14px 16px;
  transition: border-color .25s var(--ease), box-shadow .25s var(--ease);
}
.story-card + .story-card { margin-top: 10px; }
.story-card:hover { box-shadow: var(--shadow-card); }
.story-card-head {
  display: flex;
  align-items: baseline;
  gap: 10px;
}
.story-title { font-weight: 600; color: var(--ink); }
.story-for { font-size: 13px; color: var(--ink-soft); flex: 1; }
.story-edit, .story-remove {
  font: inherit;
  font-size: 14px;
  line-height: 1;
  border: none;
  background: transparent;
  color: var(--ink-faint);
  cursor: pointer;
  padding: 4px 6px;
  border-radius: var(--r-sm);
  transition: color .2s var(--ease), background .2s var(--ease);
}
.story-edit:hover { color: var(--accent); background: var(--accent-wash); }
.story-remove:hover { color: var(--accent-ink); background: var(--accent-wash); }
.story-wants {
  margin: 8px 0 0;
  padding-left: 18px;
  color: var(--ink-soft);
  font-size: 14px;
}
.story-wants li { margin: 2px 0; }
.story-sothat {
  margin: 8px 0 0;
  font-size: 13px;
  color: var(--accent-ink);
}
.add-story { margin-top: 14px; }

/* Refinement controls: review button + the shared-design opt-ins */
.refine-controls {
  margin-top: 18px;
  padding-top: 16px;
  border-top: 1px solid var(--line-soft);
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.review-btn { align-self: flex-start; }
.opt-in {
  display: flex;
  align-items: flex-start;
  gap: 10px;
  font-size: 14px;
  color: var(--ink-soft);
  cursor: pointer;
}
.opt-in input { margin-top: 3px; accent-color: var(--accent); }
.historical-note {
  font-size: 13px;
  color: var(--accent-ink);
  background: var(--accent-wash);
  padding: 8px 12px;
  border-radius: var(--r-sm);
  margin: 0;
}

/* ---- live: maintenance panel ------------------------------------------ */
/* Calm, secondary. Sits below the live actions and never competes with them. */
.maintenance-panel {
  margin-top: 40px;
  padding: 20px 22px;
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: var(--r-md);
  box-shadow: var(--shadow-card);
  text-align: left;
  animation: rise .8s var(--ease) both;
  animation-delay: .25s;
}
.maintenance-header {
  display: flex;
  align-items: center;
  gap: 10px;
  margin-bottom: 10px;
}
.maintenance-icon {
  font-size: 14px;
  color: var(--good);
  line-height: 1;
}
.maintenance-title {
  font-size: 13px;
  font-weight: 600;
  letter-spacing: .01em;
  color: var(--ink-soft);
}
.maintenance-note {
  font-size: 14.5px;
  line-height: 1.55;
  color: var(--ink-soft);
  margin: 0 0 14px;
}
.maintenance-note:last-child { margin-bottom: 0; }
.maintenance-confirmed {
  color: var(--good);
}
.maintenance-update-btn {
  font: inherit;
  font-size: 14px;
  font-weight: 560;
  color: var(--accent-ink);
  background: var(--accent-wash);
  border: 1px solid #efd9d0;
  border-radius: 999px;
  padding: 9px 20px;
  cursor: pointer;
  transition: background .25s var(--ease), transform .2s var(--ease);
}
.maintenance-update-btn:hover {
  background: rgba(176,67,46,0.20);
  transform: translateY(-1px);
}
.maintenance-update-btn:active { transform: translateY(0); }

/* Intake style picker: palette swatches + selectable chips */
.chip.selected {
  border-color: var(--accent);
  background: var(--accent-wash);
  color: var(--accent-ink);
}
.swatch-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
  gap: 12px;
  margin-bottom: 8px;
}
.swatch {
  font: inherit;
  text-align: left;
  background: var(--surface);
  border: 1.5px solid var(--line);
  border-radius: var(--r-md);
  padding: 12px;
  cursor: pointer;
  display: flex;
  flex-direction: column;
  gap: 6px;
  transition: border-color .2s var(--ease), box-shadow .2s var(--ease);
}
.swatch:hover { box-shadow: var(--shadow-card); }
.swatch.selected { border-color: var(--accent); box-shadow: var(--shadow-card); }
.swatch-chips { display: flex; gap: 5px; }
.swatch-chip {
  width: 22px; height: 22px; border-radius: 6px; display: inline-block;
}
.swatch-name { font-weight: 600; font-size: 14px; color: var(--ink); }
.swatch-desc { font-size: 12px; color: var(--ink-soft); line-height: 1.35; }

/* Persistence banner — shown only when version-history durability is degraded.
   Calm and informative, not alarming: a soft amber wash, a small dot, plain text.
   Sits above the rail so it reads as ambient status, not an error modal. */
.persist-banner {
  display: flex; align-items: center; gap: 10px;
  padding: 9px 18px;
  background: rgba(202,138,4,0.10);    /* dark amber wash */
  border-bottom: 1px solid rgba(202,138,4,0.3);
  color: #fbbf24;
  font-size: 13px; line-height: 1.4;
}
.persist-banner-dot {
  flex: none; width: 8px; height: 8px; border-radius: 50%;
  background: #d9a441;                 /* amber dot — noticeable, not urgent */
}
.persist-banner-text { font-weight: 500; }

/* ===================================================================== */
/* Edition switcher — flip between the two surfaces in one window.        */
/* ===================================================================== */
.edition-switcher {
  display: flex; align-items: center; gap: 16px;
  padding: 8px 16px;
  background: var(--ink);
  color: #f4f1ea;
  /* Full width so app-root's align-items:center can't shrink it to content
     width (which differs per view and shifted the toolbar). */
  width: 100%;
}
.edition-brand { font-weight: 700; letter-spacing: .02em; font-size: 14px; }
.edition-tabs { display: flex; gap: 4px; background: #00000033; border-radius: 9px; padding: 3px; }
.edition-tab {
  border: none; background: transparent; color: #d8d3c8;
  font-size: 13px; font-weight: 600; padding: 6px 14px; border-radius: 7px;
  cursor: pointer; transition: background .15s var(--ease), color .15s var(--ease);
}
.edition-tab:hover { color: #fff; }
.edition-tab.on { background: var(--accent); color: #fff; }
.edition-hint { margin-left: auto; font-size: 12px; color: #b7b1a5; font-style: italic; }

/* Start over — a quiet reset on the right of the consumer rail. */
.rail-row { display: flex; align-items: center; }
.rail-row .rail { flex: 1; }
.btn-restart {
  flex: none; margin-right: 18px;
  border: 1px solid var(--line); background: var(--surface); color: var(--ink-soft);
  font-size: 12.5px; font-weight: 600; padding: 6px 13px; border-radius: 8px;
  cursor: pointer; transition: border-color .15s var(--ease), color .15s var(--ease);
}
.btn-restart:hover { border-color: var(--accent); color: var(--accent-ink); }

/* ===================================================================== */
/* The enterprise cockpit — a dense, single-pane control surface.        */
/* ===================================================================== */
.cockpit { display: flex; flex-direction: column; flex: 1; min-height: 0; width: 100%; background: transparent; }

/* Top bar */
.cockpit-topbar { padding: 10px 16px; border-bottom: 1px solid var(--line); background: var(--surface); }
.topbar-line1 { display: flex; align-items: center; gap: 12px; }
.topbar-brand { font-weight: 700; font-size: 13px; color: var(--ink); }
.topbar-story { font-size: 13px; color: var(--ink-soft); }
.topbar-status { margin-left: auto; font-size: 11px; font-weight: 700; letter-spacing: .04em; padding: 3px 9px; border-radius: 6px; }
/* Toast notifications (top-right overlay). */
/* A separate top-layer overlay: fixed to the viewport, above everything, and
   click-through (pointer-events:none) except on the toasts themselves. */
.server-line {
  position: fixed; left: 50%; bottom: 18px; transform: translateX(-50%); z-index: 2147483000;
  display: flex; align-items: center; gap: 12px; max-width: min(720px, calc(100vw - 160px));
  padding: 10px 14px; border: 1px solid var(--danger-color, #b42318); border-radius: 10px;
  background: var(--surface); color: var(--ink); font-size: 13px; line-height: 1.45;
  box-shadow: 0 8px 28px rgba(0,0,0,.18);
}
.server-line button { flex: none; }
.toast-host { position: fixed; top: 14px; right: 14px; z-index: 2147483000; display: flex; flex-direction: column; gap: 8px; width: 360px; max-width: calc(100vw - 28px); pointer-events: none; }
.toast { pointer-events: auto; display: flex; align-items: flex-start; gap: 8px; padding: 10px 12px; border-radius: 10px; border: 1px solid var(--line); background: var(--surface); box-shadow: 0 8px 28px rgba(0,0,0,.18); font-size: 12px; line-height: 1.45; animation: toast-in .18s ease-out; }
@keyframes toast-in { from { opacity: 0; transform: translateY(-6px); } to { opacity: 1; transform: none; } }
.toast-label { font-weight: 700; font-size: 10px; letter-spacing: .06em; padding: 2px 6px; border-radius: 5px; flex: none; margin-top: 1px; }
.toast-msg { color: var(--ink); flex: 1; min-width: 0; overflow-wrap: anywhere; max-height: 50vh; overflow-y: auto; }
.toast-close { background: none; border: none; font-size: 17px; line-height: 1; color: var(--ink-faint); cursor: pointer; flex: none; width: 20px; height: 20px; border-radius: 5px; display: flex; align-items: center; justify-content: center; margin: -1px -3px 0 0; }
.toast-close:hover { background: rgba(0,0,0,.08); color: var(--ink); }
.toast.info { border-color: rgba(47,95,158,0.40); }
.toast.info .toast-label { background: rgba(47,95,158,0.20); color: #7ca8e0; }
.toast.warning { border-color: rgba(202,138,4,0.5); background: rgba(202,138,4,0.10); }
.toast.warning .toast-label { background: rgba(202,138,4,0.22); color: #fbbf24; }
.toast.error { border-color: rgba(220,38,38,0.45); background: rgba(220,38,38,0.10); }
.toast.error .toast-label { background: rgba(220,38,38,0.22); color: #f87171; }

/* Stage tabs: now clickable buttons, not inert spans. */
.stage-tab { cursor: pointer; background: none; border: none; font: inherit; }
.stage-tab.view { box-shadow: inset 0 -2px 0 var(--accent); }
.fleet-idle { font-size: 12px; color: var(--ink-faint); }
.gate-tally.idle { color: var(--ink-faint); }
.stage-name { font-size: 12px; font-weight: 700; letter-spacing: .04em; text-transform: uppercase; color: var(--accent); margin: 2px 0 8px; }
.stage-not-reached { font-size: 12px; color: var(--ink-faint); margin-top: 10px; font-style: italic; }
.stage-not-reached-now { font-weight: 700; font-style: normal; }

/* Onboard view. */
/* Wide enough for the grouped rules + findings tables to breathe; prose blocks below
   cap their own line length for readability. */
/* The 88px at the end of a page, here and on the other scrolling pages (`.page`, `.pg-inner`), is
   the room of the two floating buttons (22px from the edge, 46px high): nothing at the very end of
   a page stays under them. */
.onboard { max-width: 1180px; margin: 0 auto; padding: 28px 24px 88px; }
.onboard-sub, .scan-section-sub, .scan-domains-note { max-width: 90ch; }
.onboard-head { margin-bottom: 18px; }
.onboard-title { font-size: 19px; font-weight: 700; color: var(--ink); }
.onboard-sub { font-size: 13px; color: var(--ink-soft); margin-top: 5px; line-height: 1.5; }
.onboard-paths { display: flex; gap: 12px; margin-bottom: 16px; }
.onboard-path { flex: 1; text-align: left; cursor: pointer; background: var(--surface); border: 1px solid var(--line); border-radius: 10px; padding: 12px 14px; display: flex; flex-direction: column; gap: 3px; }
.onboard-path.on { border-color: var(--accent); box-shadow: 0 0 0 1px var(--accent); }
.onboard-path-h { font-weight: 700; font-size: 13px; color: var(--ink); }
.onboard-path-d { font-size: 12px; color: var(--ink-soft); }
.propose-failure { display: flex; gap: 12px; align-items: center; justify-content: space-between; background: rgba(220,38,38,0.10); border: 1px solid rgba(220,38,38,0.4); border-radius: 10px; padding: 10px 14px; margin-top: 10px; }
.propose-failure-text { margin: 0; }
.propose-partial { background: rgba(217,119,6,0.10); border: 1px solid rgba(217,119,6,0.4); border-radius: 10px; padding: 10px 14px; margin-top: 10px; }
.propose-partial-text { margin: 0; }
.onboard-gate { display: flex; gap: 10px; align-items: flex-start; background: rgba(202,138,4,0.10); border: 1px solid rgba(202,138,4,0.4); border-radius: 10px; padding: 12px 14px; margin-bottom: 16px; }
.onboard-gate-dot { width: 8px; height: 8px; border-radius: 50%; background: #ca8a04; margin-top: 5px; flex: none; }
.onboard-gate-h { font-weight: 700; font-size: 13px; color: #fbbf24; }
.onboard-gate-b { font-size: 12px; color: var(--ink-soft); margin-top: 3px; line-height: 1.5; }
/* Feature B (backend-safety gate): the "add a key or enable CLI" hint on a `Blocked` scan. */
.onboard-gate-hint { font-size: 12px; color: var(--ink-soft); margin-top: 6px; line-height: 1.5; font-style: italic; }
.mono { font-family: "Courier Prime", ui-monospace, SFMono-Regular, Menlo, monospace; font-size: .92em; }
.onboard-repo-block { display: flex; flex-direction: column; gap: 6px; margin-bottom: 22px; }
.onboard-repo-label { font-size: 12px; color: var(--ink-soft); }
.onboard-repos-input { width: 100%; box-sizing: border-box; padding: 9px 11px; border: 1px solid var(--line); border-radius: 8px; font: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 13px; resize: vertical; }

/* Non-blocking onboarding note (replaces the old connect-GitHub gate). */
.onboard-note { font-size: 12px; color: var(--ink-soft); background: var(--surface); border: 1px solid var(--line); border-radius: 8px; padding: 9px 12px; margin-bottom: 16px; line-height: 1.5; }

/* Added-repos list (browse-only onboarding): one chip per local repo, with a remove ×. */
.onboard-repos-empty { font-size: 13px; color: var(--ink-faint); padding: 9px 11px; border: 1px dashed var(--line); border-radius: 8px; }
.onboard-repos-list { display: flex; flex-direction: column; gap: 4px; }
.onboard-repo-chip { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 7px 10px; border: 1px solid var(--line); border-radius: 8px; background: var(--paper); }
.onboard-repo-chip-name { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 13px; color: var(--ink); }
.onboard-repo-chip-x { border: none; background: transparent; color: var(--ink-faint); font-size: 13px; line-height: 1; cursor: pointer; padding: 2px 5px; border-radius: 5px; transition: background .12s var(--ease), color .12s var(--ease); }
.onboard-repo-chip-x:hover { background: rgba(176,67,46,0.22); color: var(--ink); }

/* Custom rules panel (#49): author free-text rules that appear in the Custom / Custom Global
   table groups. Sits above the proposed-rules table. */
.custom-rules { border: 1px solid var(--line); border-radius: 10px; padding: 12px 14px; margin: 12px 0 16px; background: var(--surface); }
.custom-rules-head { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
.custom-rules-title { font-weight: 700; font-size: 13px; color: var(--ink); margin-right: auto; }
.custom-rules-sub { font-size: 12px; color: var(--ink-soft); margin: 6px 0 0; line-height: 1.5; }
.custom-rules-empty { font-size: 12px; color: var(--ink-faint); margin: 8px 0 0; }
.custom-rules-list { display: flex; flex-direction: column; gap: 4px; margin-top: 8px; }
.custom-rule-row { display: flex; align-items: center; gap: 8px; padding: 6px 8px; border: 1px solid var(--line); border-radius: 8px; background: var(--paper); }
.custom-rule-name { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 13px; color: var(--ink); }
.custom-rule-scope { font-size: 11px; color: var(--ink-soft); background: var(--accent-wash); border-radius: 5px; padding: 2px 7px; }
/* Push the Edit/Delete pair to the right; they share the row's 8px gap. */
.custom-rule-row .btn-edit-sm { margin-left: auto; }
.custom-rule-editor { display: flex; flex-direction: column; gap: 8px; margin-top: 10px; padding-top: 10px; border-top: 1px solid var(--line); }
.custom-rule-editor-actions { display: flex; align-items: center; gap: 8px; }
.custom-rule-editor-actions .custom-rule-scope { margin-right: auto; }
.custom-rule-editor-actions .btn-run { margin-bottom: 0; }
.onboard-cta {
  align-self: flex-start;
  padding: 9px 16px; border-radius: 8px; border: none;
  background: var(--accent); color: #fff; font-weight: 700; font-size: 13px; cursor: pointer;
  transition: background .15s var(--ease);
}
.onboard-cta:hover:not(:disabled) { background: var(--accent-ink); }
.onboard-cta:disabled { background: var(--line); color: var(--ink-faint); cursor: not-allowed; }
.onboard-steps { display: flex; flex-direction: column; gap: 12px; }
.onboard-step { display: flex; gap: 12px; align-items: flex-start; }
.onboard-step-n { width: 22px; height: 22px; flex: none; border-radius: 50%; background: var(--surface); border: 1px solid var(--line); color: var(--ink-soft); font-size: 12px; font-weight: 700; display: flex; align-items: center; justify-content: center; }
.onboard-step-h { font-weight: 700; font-size: 13px; color: var(--ink); }
.onboard-step-b { font-size: 12px; color: var(--ink-soft); margin-top: 2px; line-height: 1.5; }
.scan-results { margin-top: 18px; }
.scan-note { font-size: 12px; color: #fbbf24; background: rgba(202,138,4,0.10); border: 1px solid rgba(202,138,4,0.4); border-radius: 8px; padding: 8px 11px; margin-bottom: 12px; }
/* Feature B (backend-safety gate): a `⚠ COMPLIANCE:` note (CliFallbackWarn — the scan ran on
   the operator's personal Claude subscription, not the API) pulled out of the routine
   `.scan-note` line into its own higher-alarm banner. Reuses the `.scan-stat-n.high` red so a
   compliance event reads at a different severity than an ordinary amber coverage note. */
.compliance-warning-banner { display: flex; gap: 10px; align-items: flex-start; background: rgba(154,53,38,0.12); border: 1px solid rgba(154,53,38,0.45); border-radius: 8px; padding: 10px 12px; margin-bottom: 12px; }
.compliance-warning-icon { font-size: 15px; line-height: 1; color: #9a3526; flex: none; margin-top: 1px; }
.compliance-warning-title { font-size: 12px; font-weight: 700; color: #9a3526; margin: 0; }
.compliance-warning-text { font-size: 12px; color: var(--ink); margin: 3px 0 0; line-height: 1.5; }
.scan-summary { display: flex; gap: 18px; margin-bottom: 16px; }
.scan-stat { font-size: 12px; color: var(--ink-soft); }
.scan-stat-n { font-size: 16px; font-weight: 700; color: var(--ink); margin-right: 4px; }
.scan-stat-n.high { color: #9a3526; }
.scan-section-h { font-size: 13px; font-weight: 700; color: var(--ink); margin: 18px 0 2px; }
.scan-section-sub { font-size: 12px; color: var(--ink-soft); margin-bottom: 8px; line-height: 1.5; }
.scan-stacks { display: flex; flex-direction: column; gap: 4px; margin: 12px 0; }
.scan-stack { display: flex; gap: 10px; align-items: baseline; font-size: 12px; }
.scan-stack-repo { font-weight: 700; color: var(--ink); font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
.scan-stack-tech { color: var(--ink-soft); }
.scan-stack-entry { display: flex; flex-direction: column; gap: 2px; }
/* The AI app chip (#370): the stack's one chip, so the reason the repo counts as an AI app is seen. */
.scan-stack-chip { font-size: 11px; font-weight: 600; padding: 1px 8px; border-radius: 999px; border: 1px solid var(--line); background: var(--surface); color: var(--ink); }
.scan-stack-ai { border-color: var(--accent); background: var(--accent-wash); color: var(--ink); }
.scan-stack-found { font-size: 12px; color: var(--ink-soft); margin: 0; overflow-wrap: anywhere; }
.findings-toolbar { display: flex; flex-wrap: wrap; gap: 8px; margin-bottom: 8px; }

/* Critical (security) row highlight: applied to the whole <tr> via chorale's
   row_class hook (replaces the old per-cell stripe). A red left border + faint red tint
   marks the security-floor rows unmistakably; selection background still composes over it. */
.finding-row-critical > td:first-child { box-shadow: inset 4px 0 0 0 #d4332b; }
/* Inside a chorale table only: chorale's inline separator on the first cell beats the plain rule,
   so the edge there is !important and redraws the separator. Scoped to .chorale-root so the queue
   and tree tables (which reuse the class) keep their own first-cell markers. */
.chorale-root .finding-row-critical > td:first-child { box-shadow: inset 4px 0 0 0 #d4332b, inset 0 -1px 0 0 var(--chorale-separator-color, rgba(0, 0, 0, 0.25)) !important; }
/* A row the release gate holds (work order E): a wider, darker edge and its own tint, so it reads
   apart from the critical highlight even on a critical row. chorale gives the checkbox cell an
   inline box-shadow (its row separator), which beats any stylesheet rule, so the edge is
   !important and carries the separator itself, in the colour chorale sets on the row (so a
   selected row keeps its divider colour). The critical edge needs the same. */
.finding-row-held > td:first-child { box-shadow: inset 7px 0 0 0 #8f1d1d; }
.chorale-root .finding-row-held > td:first-child { box-shadow: inset 7px 0 0 0 #8f1d1d, inset 0 -1px 0 0 var(--chorale-separator-color, rgba(0, 0, 0, 0.25)) !important; }
/* A row the release gate holds (work order E): the status cell is red AND says so in words. */
.held-status { display: inline-block; padding: 1px 8px; border-radius: 10px; font-size: 12px; font-weight: 600; color: #fff; background: #d4332b; white-space: nowrap; }
.finding-row-critical > td { background: rgba(212, 51, 43, 0.06); }
/* After the critical tint, so a row that is both critical and held shows the held tint. */
.finding-row-held > td { background: repeating-linear-gradient(135deg, rgba(220, 38, 38, 0.26) 0 6px, rgba(220, 38, 38, 0.10) 6px 12px); }

/* Needs-a-choice row highlight (proposed-rules table): a SELECTED rule with alternatives but
   no chosen option. Amber tint + left border marks the rows that block audit/arm until the
   architect picks an alternative; clears once a choice is made (row reverts to normal blue).
   The class is only applied to selected rows, so this must out-specify chorale's selected-row
   rule (`.chorale-root tr[data-chorale-row-selected="true"] > td`, specificity 0,2,2) — the
   extra attribute selector here makes it 0,3,2 so the amber wins over the blue. */
.chorale-root tr.rule-row-needs-choice[data-chorale-row-selected="true"] > td {
  background: rgba(217, 158, 22, 0.18);
}
.chorale-root tr.rule-row-needs-choice[data-chorale-row-selected="true"] > td:first-child {
  box-shadow: inset 4px 0 0 0 #d99e16;
}

/* Why-are-the-buttons-disabled banner: sits under the proposed-rules table, above the
   audit/apply buttons. Amber to match the needs-a-choice row highlight. */
.rule-gate-warning {
  display: flex; align-items: flex-start; gap: 8px;
  margin: 0 0 8px; padding: 9px 12px;
  background: rgba(217, 158, 22, 0.10); border: 1px solid rgba(217, 158, 22, 0.45);
  border-radius: var(--r-sm); color: var(--ink-soft); font-size: 13px; line-height: 1.4;
}
.rule-gate-warning-icon { color: #b8860b; font-size: 14px; line-height: 1.3; flex-shrink: 0; }
.rule-gate-warning strong { color: var(--ink); font-weight: 600; }

/* The `.findings-key` legend was REMOVED with its markup (design §9.5); its rules are gone
   with it so the stylesheet cannot keep a dead selector alive for a future reintroduction. The
   red full-row critical highlight it purported to explain is `.finding-row-critical`, which
   stays. */

/* Order bar above the findings table (Pass 2 step 2): which order the Queue is showing, and
   one click back to the curated default. Sits flush against the sticky header it describes so
   the sentence and chorale's own ↑/↓ arrow read together. The `.manual` state is deliberately
   the louder one — the default is the resting state and should not shout, but "you are looking
   at your own cut, not the curated order" is worth an accent. */
.queue-order {
  display: flex; align-items: center; flex-wrap: wrap; gap: 10px;
  margin: 0 0 6px; font-size: 12px; line-height: 1.4;
}
.queue-order-eyebrow {
  flex: none; text-transform: uppercase; letter-spacing: 0.06em;
  font-size: 10px; font-weight: 700; color: var(--ink-faint);
}
/* The order preset select (work order B.4): how the Queue is cut, beside the sentence that says
   which order is on screen. */
.queue-order-preset { display: inline-flex; align-items: center; gap: 6px; flex: none; }
.queue-order-select {
  padding: 3px 8px; border: 1px solid var(--line); border-radius: 7px; font: inherit;
  font-size: 12px; background: var(--paper); color: var(--ink); cursor: pointer;
}
.queue-order-value { color: var(--ink-soft); cursor: help; }
.queue-order-value.manual { color: var(--ink); font-weight: 600; }
.findings-toolbar + .queue-order { margin-top: 2px; }

/* The Queue's group header, on ONE line (#800; Pass 2 step 2, design §2/§4). chorale draws the
   chevron and the group checkbox; this is the content beside them: the rule id (the hub link),
   the deviation sentence, the row count, then right-aligned the rule-level decisions and the
   Option button. Nothing wraps: the sentence truncates with an ellipsis first and the buttons
   never shrink or hide. chorale sets the content span `display: inline-block` with an inline
   style, so the width and overflow are set here with `!important`. */
.queue-split-table .chorale-group-header-content {
  display: inline-block !important; width: calc(100% - 2.75rem); min-width: 0;
  vertical-align: middle;
}
.queue-hdr {
  display: flex; align-items: center; gap: 10px; width: 100%; min-width: 0;
  font-size: 12px; font-weight: 400; line-height: 1.3; white-space: nowrap;
}
.queue-hdr-rule { font-weight: 700; color: var(--ink); flex: none; }
.queue-hdr-sentence {
  flex: 1 1 0; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
  color: var(--ink-soft);
}
.queue-hdr-label { color: var(--ink); font-weight: 600; }
.queue-hdr-count { flex: none; color: var(--ink-faint); font-size: 11px; }
.queue-hdr-actions { flex: none; display: inline-flex; align-items: center; gap: 6px; }
/* Both rule-level buttons keep their intrinsic width; Confirm renders first because it is the
   far more common answer for a deviation group (see `QueueRuleHeader`'s docs). */
.deviation-bulk-stack, .deviation-bulk-confirm, .deviation-bulk-fp, .queue-opt-button { flex: none; white-space: nowrap; }
/* The Option popover: placed from its button's rect (fixed, so no scroll box clips it), closed by Esc or a click on the backdrop. */
.queue-opt { position: relative; display: inline-flex; }
.queue-opt-backdrop { position: fixed; inset: 0; z-index: 19; background: transparent; }
.queue-opt-pop {
  position: fixed; z-index: 20; width: 360px; overflow-y: auto;
  padding: 10px 12px; border: 1px solid var(--line); border-radius: var(--r-sm);
  background: var(--paper); box-shadow: 0 6px 20px rgba(0,0,0,0.25); white-space: normal;
}

/* ── THE DOCKED DETAIL PANE (Pass 2 step 4, design §2; the owner's Q5 ruling §13) ──────────
   The Queue table and its pane, side by side. The pane is a flex sibling of the table rather
   than content inside it: chorale's `detail_renderer` is an expandable INLINE row
   detail (`<tr><td colspan=N>` beneath its parent row), and an inline panel would push every
   row below it down the page, so cursor-down-read-decide would reflow the table under the
   cursor on every move. See `FindingDetailPane`'s doc comment.

   The pane is sticky so it stays beside the cursor through a long scroll, and it has its own
   scroll context so a merged row's site list cannot push the disposition controls off screen
   — the controls are the whole point of the surface. Below 1100px the split stacks, because
   two 420px columns in a 900px window is two unusable columns. */
/* The table and its pane fill the width they are given (the app root centres its children, which
   cuts a table wider than the page off on BOTH sides), and the table scrolls inside its own
   column from the left edge. */
.queue-split { display: flex; align-items: flex-start; gap: 12px; width: 100%; min-width: 0; align-self: stretch; box-sizing: border-box; }
.queue-split-table { flex: 1 1 auto; min-width: 0; overflow-x: auto; }
.finding-pane {
  flex: 0 0 380px; align-self: flex-start; position: sticky; top: 8px;
  max-height: calc(100vh - 120px); overflow-y: auto;
  padding: 10px 12px; border: 1px solid var(--line); border-radius: 4px;
  background: var(--surface); font-size: 12px; line-height: 1.5;
}
/* The focus ring is load-bearing, not decoration: "the detail pane holds focus" is the
   condition the disposition keys are scoped to, so the curator has to be able to SEE it. */
.finding-pane:focus,
.finding-pane:focus-within { outline: 2px solid #4a90e2; outline-offset: 1px; }
@media (max-width: 1100px) {
  .queue-split { flex-direction: column; }
  .finding-pane { flex: 1 1 auto; width: 100%; position: static; max-height: none; }
  /* Stacked under the table, a pane with no row would draw an empty box. */
  .finding-pane-empty { display: none; }
}
.pane-head { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; margin-bottom: 6px; }
.pane-rule { font-weight: 700; color: var(--ink); }
.pane-pos { margin-left: auto; color: var(--ink-faint); font-size: 11px; }
.pane-full-detail { flex: none; }
.pane-meta { display: flex; flex-wrap: wrap; gap: 6px; margin-bottom: 6px; }
/* A deviation's structured claim, in the pane for the same reason it is on the group header:
   it is the thing the disposition agrees or disagrees with. */
.pane-claim {
  margin: 0 0 8px; padding: 6px 8px; border-left: 3px solid #4a90e2;
  background: var(--surface-alt, transparent); color: var(--ink); font-weight: 600;
}
/* Decision memory (work order B.5): what the draft already decided about this shape. Information
   only, so it is quiet: no fill, no button look. The reason in it is text. */
.pane-previously {
  margin: 0 0 8px; padding: 0 0 0 8px; border-left: 3px solid var(--line);
  color: var(--ink-soft); font-size: 12px; overflow-wrap: anywhere;
}
/* Review flags (M4): what the engine flagged on this row. Quiet chips, text only. */
.pane-review-flags { margin: 0 0 8px; display: flex; flex-wrap: wrap; gap: 4px; }
.review-flag-chip {
  padding: 1px 8px; border: 1px solid var(--line); border-radius: 10px;
  color: var(--ink-soft); font-size: 12px; overflow-wrap: anywhere;
}
/* The progress strip (work order B.7): one line of counts above the table. */
.progress-strip {
  margin: 0 0 8px; color: var(--ink-soft); font-size: 13px;
  font-variant-numeric: tabular-nums;
}
.progress-strip .progress-counts { color: var(--ink); }
/* The review timer's part of the strip (step 7a, internal): its state, the Pause / Resume button
   and the door to the internal stats. Wraps on a narrow window instead of overflowing. */
.progress-strip { display: flex; flex-wrap: wrap; align-items: center; column-gap: 2px; row-gap: 4px; }
.progress-timer { display: inline-flex; align-items: center; gap: 6px; }
.progress-timer-btn, .progress-stats-btn { margin-left: 6px; }
.review-stats { max-width: 760px; }
.review-stats-head { margin: 14px 0 4px; font-size: 13px; }
.review-stats-total { margin: 4px 0; font-variant-numeric: tabular-nums; }
.review-stats-table { width: 100%; border-collapse: collapse; font-size: 12px; font-variant-numeric: tabular-nums; }
.review-stats-table th, .review-stats-table td { text-align: left; padding: 3px 8px 3px 0; border-bottom: 1px solid var(--line); }
/* The Run figures panel (#293): one table, view buttons above it, Copy below. */
.run-figures-views { display: flex; gap: 6px; margin: 10px 0 6px; flex-wrap: wrap; }
.run-figures-table td:first-child { color: var(--ink); font-weight: 600; }
.run-figures-empty td { color: var(--ink-faint); font-weight: 400; }
.run-figures .cost-panel-actions { margin-top: 10px; align-items: center; }
.pane-snippet {
  margin: 0 0 8px; padding: 6px 8px; overflow-x: auto;
  border: 1px solid var(--line); border-radius: 3px;
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11px;
  white-space: pre-wrap; word-break: break-word;
}
/* The pane's code context (work order B.3): the stored line and three lines either side, under
   the stored snippet. Reuses the finding modal's `.finding-ctx-*` line styling; only the frame
   differs, to sit tight under the snippet it extends. */
.pane-ctx { margin: -4px 0 8px; font-size: 11px; line-height: 1.5; border-radius: 3px; }
/* The review pane's code comes after the pane is open, so its place has one height from the start: seven
   lines and a scroll bar. Code that made room for itself pushed the decision buttons down (#779). */
.pane-ctx-slot { flex: none; height: 164px; margin: 2px 0 6px; box-sizing: border-box; }
.pane-ctx-slot .pane-ctx { height: 100%; margin: 0; box-sizing: border-box; overflow: auto; }
.pane-ctx-none {
  height: 100%; margin: 0; padding: 8px 10px; box-sizing: border-box; font-size: 11.5px;
  border: 1px dashed var(--line); border-radius: 8px; color: var(--ink-faint);
}
/* Absorbed sites (design §6) — the full-disclosure surface C5 lacked. A consequence site is
   visually subordinated rather than hidden: it IS a place the defect reaches, it just has no
   independently-fixable code of its own. */
.pane-sites { list-style: none; margin: 0 0 8px; padding: 0; }
.pane-site {
  display: flex; flex-wrap: wrap; align-items: baseline; gap: 6px;
  padding: 3px 0; border-bottom: 1px solid var(--line);
}
.pane-site:last-child { border-bottom: none; }
.pane-site-primary .pane-site-loc { font-weight: 700; }
.pane-site-consequence { padding-left: 12px; opacity: 0.82; }
.pane-site-sub {
  flex: none; text-transform: uppercase; letter-spacing: 0.06em;
  font-size: 9px; font-weight: 700; color: var(--ink-faint);
}
.pane-site-loc { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11px; }
.pane-site-rule { color: var(--ink-faint); font-size: 11px; }
.pane-site-snippet { flex: 1 1 100%; color: var(--ink-soft); font-size: 11px; }
.pane-fix-head { display: flex; align-items: baseline; gap: 8px; }
.pane-effort { flex: none; }
/* The five-second undo (Q5). Docked in the pane rather than in the app-wide toast stack: that
   stack's cards are informational and run their own timer, while this one carries an action
   whose window is the model's, and it has to sit where the curator's eyes already are. */
.pane-undo {
  display: flex; align-items: center; gap: 8px;
  margin: 8px 0; padding: 6px 8px; border-radius: 3px;
  border: 1px solid #4a90e2; background: rgba(74, 144, 226, 0.12);
}
.pane-undo-msg { flex: 1 1 auto; min-width: 0; }
.pane-undo-btn { flex: none; }
.pane-undo-left { flex: none; color: var(--ink-faint); font-variant-numeric: tabular-nums; }
/* A closed or used undo bar (#779): it keeps its place and words, quietly, with no live button. */
.pane-undo.spent { border-color: var(--line); background: transparent; color: var(--ink-faint); }
.pane-undo.spent .pane-undo-btn, .pane-undo.spent .pane-undo-left { visibility: hidden; }
.visually-hidden {
  position: absolute; width: 1px; height: 1px; margin: -1px; padding: 0; border: 0;
  overflow: hidden; clip: rect(0 0 0 0); white-space: nowrap;
}
.pane-reason-prompt {
  display: flex; flex-direction: column; gap: 4px;
  margin: 8px 0; padding: 8px; border-radius: 3px;
  border: 1px solid var(--line); border-left: 3px solid #d4a017;
}
.pane-reason-input { width: 100%; }
.pane-prompt-actions { display: flex; gap: 6px; }
/* THE QUEUE TOOLBAR'S ON-DEMAND REASON PROMPT (design §3, §9.2) — the replacement for the two
   always-visible textareas. Deliberately the SAME amber-edged card as the pane's prompt: it is
   the same act (a required justification, raised by the gesture that needs it), and giving one
   of them its own look would suggest they are two different mechanisms. */
.queue-reason-prompt {
  display: flex; flex-direction: column; gap: 4px;
  margin: 8px 0; padding: 8px; border-radius: 3px;
  border: 1px solid var(--line); border-left: 3px solid #d4a017;
}
.queue-reason-input { width: 100%; min-width: 220px; resize: vertical; font-family: inherit; }
.queue-prompt-actions { display: flex; align-items: center; gap: 6px; }
/* The primary's margin below is for a button on its own: in a row it lifts it over the one beside it. */
.queue-prompt-actions .btn-run, .engine-answers .btn-run { margin-bottom: 0; }
.pane-actions {
  display: flex; flex-wrap: wrap; gap: 6px; align-items: center;
  margin-top: 10px; padding-top: 8px; border-top: 1px solid var(--line);
}
/* The armed/off indicator. Its text comes from `pane_keys_armed`, which is DEFINED as "would
   C produce a command" — so a pane that looks armed while the handler refuses is not
   reachable. The two states are deliberately different colours: a curator about to press C
   should be able to tell at a glance whether it will land. */
.pane-keys, .keys-hint-room {
  flex: 1 1 100%; font-size: 10px; letter-spacing: 0.03em;
}
/* Above the decision buttons the line has room for its longest text from the start. A press on a
   button moves the focus, and the line changes on the way: with one row for "off" and two for
   "armed" the button moved between the press and the release, and the decision was lost. In
   Review's tree lane the detail is under the line in a narrow window. */
.finding-pane .pane-keys, .tree-lane .pane-keys { min-height: 3em; line-height: 1.5; }
.pane-keys.armed { color: var(--good); font-weight: 700; }
.pane-keys.off { color: var(--ink-faint); }
.pane-dispose { flex: none; }
.pane-empty { color: var(--ink-faint); margin: 0; }

/* The per-row Confirm button in the Unresolved toolbar. Visually first and primary (it reuses
   `btn-run`), with a margin that separates it from the two reason-bearing actions beside it:
   it is the only action in that toolbar that takes no textarea, and grouping it with the ones
   that do invites a confirm click while an unrelated reason sits half-typed next to it. */
.triage-confirm { margin-right: 10px; }

/* The rule options (audit-integrated alternative recommendation,
   docs/design/2026-09-22_audit-integrated-alternatives.md). Every multi-option rule the audit
   evaluated, including zero-violation ones, with its recommended option, a Why explanation and
   a Change dropdown that stages an override. Two surfaces over one source (#800): the Option
   popover on a rule's group header, and the Rule options view of the Queue's table. */
.rule-options-view { margin: 4px 0 16px; }
.rec-panel-sub { font-size: 12px; color: var(--ink-soft); margin-bottom: 10px; line-height: 1.5; }
/* Uniform card: column layout (header block, then "Evaluated against" line, then the Change
   dropdown on its own full-width line) so every row reads the same regardless of content width —
   previously `flex-wrap: wrap` let the "Evaluated against" block land beside OR below the header
   depending on how long the title/evidence text was. */
.rec-row {
  display: flex; flex-direction: column; gap: 8px; padding: 10px 12px;
  border: 1px solid var(--line); border-radius: var(--r-sm); background: var(--paper);
}
.rec-row-main { display: flex; flex-direction: column; gap: 2px; }
.rec-row-id { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; font-weight: 700; color: var(--ink); }
.rec-row-title { font-size: 12px; color: var(--ink-soft); }
.rec-row-count { font-size: 11px; color: var(--ink-faint); }
.rec-line { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; font-size: 12.5px; color: var(--ink-soft); }
.rec-line strong { color: var(--ink); }
.rec-evidence { display: block; font-size: 11.5px; color: var(--ink-faint); font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
.rec-not-applicable { display: inline-block; font-size: 10px; font-weight: 800; letter-spacing: .03em; text-transform: uppercase; padding: 2px 8px; border-radius: 999px; background: rgba(217,158,22,0.18); color: #b8860b; }
.rec-select { width: 100%; box-sizing: border-box; padding: 5px 8px; border: 1px solid var(--line); border-radius: 7px; font: inherit; font-size: 12px; background: var(--paper); color: var(--ink); }
.rec-badge { font-size: 10px; font-weight: 800; letter-spacing: .03em; text-transform: uppercase; padding: 2px 8px; border-radius: 999px; white-space: nowrap; }
.rec-badge-ai { background: var(--accent-wash); color: var(--ink-soft); border: 1px solid var(--line); }
.rec-badge-yours { background: rgba(47,95,158,0.18); color: #7ca8e0; }
.rec-badge-pending { background: rgba(217,158,22,0.18); color: #b8860b; }
.rec-badge-accepted { background: rgba(34,139,87,0.18); color: #2f8f5b; }
.rec-hallucinated-note { display: block; font-size: 11px; font-style: italic; color: var(--ink-faint); margin-top: 4px; }
.rec-modal-reasoning { font-size: 13px; color: var(--ink); line-height: 1.6; white-space: pre-wrap; }
.rec-sticky-bar {
  position: sticky; bottom: 0; z-index: 5;
  display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 12px;
  margin: 10px 0; padding: 10px 14px;
  background: var(--paper); border: 1px solid var(--accent); border-radius: var(--r-sm);
  box-shadow: 0 -2px 10px rgba(0,0,0,0.15);
}
.rec-sticky-label { font-size: 13px; font-weight: 600; color: var(--ink); }
.alts { margin-top: 22px; }
.alts-head { display: flex; align-items: flex-start; justify-content: space-between; gap: 16px; }
.alt-row { display: flex; align-items: center; justify-content: space-between; gap: 16px; padding: 10px 0; border-bottom: 1px solid var(--line); }
.alt-row.must { background: rgba(202,138,4,0.10); border-radius: 8px; padding: 10px 12px; border-bottom: none; margin: 4px 0; }
.alt-rule { display: flex; flex-direction: column; gap: 2px; }
.alt-rule-id { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; font-weight: 700; color: var(--ink); }
.alt-rule-title { font-size: 12px; color: var(--ink-soft); }
.alt-must { display: inline-block; margin-top: 3px; font-size: 10px; font-weight: 700; letter-spacing: .04em; text-transform: uppercase; color: #8a4f1d; }
.alt-select { min-width: 280px; max-width: 420px; padding: 7px 9px; border: 1px solid var(--line); border-radius: 8px; font: inherit; font-size: 12px; background: var(--surface); }
.alt-repos { display: flex; align-items: center; flex-wrap: wrap; gap: 6px; margin-top: 6px; width: 100%; }
.alt-repos-label { font-size: 11px; color: var(--ink-faint); }
.repo-chip { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11px; padding: 3px 8px; border-radius: 999px; border: 1px solid var(--line); background: var(--surface); color: var(--ink-faint); cursor: pointer; }
.repo-chip.on { border-color: var(--accent); background: var(--accent); color: #fff; }
.proj-bar { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; margin: 14px 0 20px; }
.proj-label { font-size: 12px; color: var(--ink-soft); }
.proj-none { font-size: 12px; color: var(--ink-faint); font-style: italic; }
.proj-chip { font-size: 12px; padding: 5px 12px; border-radius: 999px; border: 1px solid var(--line); background: var(--surface); color: var(--ink-soft); cursor: pointer; }
.proj-chip.on { border-color: var(--accent); background: var(--accent); color: #fff; }
.rules-sections { display: flex; gap: 14px; flex-wrap: wrap; margin: 12px 0 16px; }
.rules-emit { display: flex; align-items: center; gap: 12px; margin-bottom: 22px; flex-wrap: wrap; }
.rules-emit-hint { font-size: 12px; color: var(--ink-soft); }
.emit-toggle { display: inline-flex; align-items: center; gap: 6px; font-size: 12px; color: var(--ink-soft); cursor: pointer; user-select: none; }
.emit-toggle.disabled { opacity: 0.45; cursor: not-allowed; }
.emit-toggle input { cursor: inherit; }
.repo-multiselect { display: flex; align-items: center; flex-wrap: wrap; gap: 10px; margin: 8px 0 6px; }
.repo-multiselect-label { font-size: 12px; font-weight: 700; color: var(--ink-soft); }
.repo-multiselect-hint { font-size: 11px; color: var(--ink-faint); font-style: italic; }
.rule-count { display: flex; flex-direction: column; min-width: 150px; padding: 12px 14px; border: 1px solid var(--line); border-radius: 10px; background: var(--surface); }
.rule-count-n { font-size: 22px; font-weight: 700; color: var(--ink); }
.rule-count-l { font-size: 12px; color: var(--ink-soft); }
.applied-list { display: flex; flex-direction: column; gap: 10px; margin-top: 12px; }
.applied-rule { border: 1px solid var(--line); border-radius: 10px; padding: 12px 14px; background: var(--surface); }
.applied-rule-head { display: flex; align-items: center; gap: 10px; }
.applied-rule-id { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; font-weight: 700; color: var(--ink); }
.applied-rule-repo { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11px; color: var(--ink-faint); }
.applied-tag { font-size: 10px; font-weight: 700; letter-spacing: .04em; text-transform: uppercase; padding: 2px 6px; border-radius: 5px; }
.applied-tag.custom { background: rgba(47,95,158,0.18); color: #7ca8e0; }
.applied-tag.drift { background: rgba(220,38,38,0.15); color: #f87171; }
.applied-rule-title { font-size: 13px; color: var(--ink); margin-top: 5px; }
.applied-rule-summary { font-size: 12px; color: var(--ink-soft); margin-top: 4px; line-height: 1.5; }
.applied-options { display: flex; flex-direction: column; gap: 3px; margin-top: 8px; }
.applied-option { display: flex; gap: 8px; font-size: 12px; color: var(--ink-faint); padding: 3px 6px; border-radius: 6px; }
.applied-option.chosen { color: var(--ink); background: #eef6f0; }
.applied-option-mark { min-width: 56px; font-size: 11px; }
.applied-option-label { color: inherit; }
.topbar-line3 { display: flex; align-items: center; gap: 7px; margin-top: 5px; font-size: 12px; color: var(--ink-soft); font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
.topbar-axis-label { color: var(--ink-faint); }
.topbar-axis-val { color: var(--ink); }
.topbar-line2 { display: flex; align-items: center; gap: 9px; margin-top: 6px; font-size: 12px; color: var(--ink-soft); font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
.topbar-meter { color: var(--ink); }
.meter-est { color: var(--ink-faint); }
.topbar-sep { color: var(--ink-faint); }
.conn-ok { color: #2f8f5b; }
.conn-warn { color: #b06a2e; }

/* Three-pane body */
.cockpit-body { flex: 1; display: grid; grid-template-columns: 250px 1fr 290px; min-height: 0; }
.cockpit-rail, .cockpit-inspector { padding: 14px; overflow-y: auto; }
.cockpit-rail { border-right: 1px solid var(--line); background: var(--rail-tint); }
.cockpit-inspector { border-left: 1px solid var(--line); background: var(--rail-tint); }
.cockpit-rail-label { font-size: 11px; font-weight: 700; letter-spacing: .06em; color: var(--ink-faint); margin: 0 0 8px; }
.cockpit-rail-label.needs { margin-top: 20px; color: var(--accent-ink); }

/* Story spine */
.spine-list { display: flex; flex-direction: column; gap: 6px; }
.spine-item {
  display: flex; flex-direction: column; gap: 6px; align-items: flex-start;
  text-align: left; border: 1px solid var(--line); background: var(--surface);
  border-radius: 9px; padding: 9px 10px; cursor: pointer;
  transition: border-color .15s var(--ease), box-shadow .15s var(--ease);
}
.spine-item:hover { border-color: var(--ink-faint); }
.spine-item.sel { border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-wash); }
.spine-title { font-size: 13px; font-weight: 600; color: var(--ink); line-height: 1.3; }
.spine-badge { font-size: 10px; font-weight: 700; letter-spacing: .04em; padding: 2px 7px; border-radius: 5px; }
.spine-new {
  margin-top: 4px; border: 1px dashed var(--line); background: transparent;
  color: var(--ink-faint); font-size: 12.5px; padding: 8px; border-radius: 9px; cursor: pointer;
}
.spine-new:hover { color: var(--accent-ink); border-color: var(--accent); }

/* Status badges (shared by spine + topbar) */
.spine-badge.neutral, .topbar-status.neutral { background: rgba(140,128,117,0.18); color: var(--ink-soft); }
.spine-badge.active,  .topbar-status.active  { background: rgba(47,95,158,0.22); color: #7ca8e0; }
.spine-badge.warn,    .topbar-status.warn    { background: rgba(202,138,4,0.18); color: #fbbf24; }
.spine-badge.done,    .topbar-status.done    { background: rgba(22,163,74,0.18); color: #4ade80; }
.spine-badge.block,   .topbar-status.block   { background: rgba(176,67,46,0.20); color: #f87171; }

/* UoW dev-status badge — compact pill shown alongside the tracker status badge in the spine.
   New=gray, In progress=accent (terracotta), Done=green. Visually distinct from spine-badge
   (lighter weight, italicized label) so the two statuses read as orthogonal layers. */
.uow-dev-badge {
  font-size: 9px; font-weight: 700; font-style: italic; letter-spacing: .04em;
  padding: 2px 6px; border-radius: 5px; text-transform: uppercase;
  border: 1px solid transparent; flex-shrink: 0;
}
.uow-dev-badge.neutral { background: #ece9e3; color: #6c6862; border-color: #dedad3; }
.uow-dev-badge.accent  { background: var(--accent-wash); color: var(--accent-ink); border-color: #e5c9bd; }
.uow-dev-badge.green   { background: #e2f1e7; color: #2f8f5b; border-color: #c5e3ce; }

/* UoW panel — appears in the center stage below the run + agent-activity blocks. */
.uow-panel {
  margin-top: 16px; border: 1px solid var(--line); border-radius: 10px;
  padding: 14px 16px; background: var(--surface);
}
.uow-panel-h {
  font-size: 10px; font-weight: 800; letter-spacing: .07em; text-transform: uppercase;
  color: var(--ink-faint); margin: 0 0 12px;
}
.uow-status-row, .uow-branch-row {
  display: flex; align-items: center; gap: 10px; margin-bottom: 10px;
}
.uow-field-label {
  font-size: 11.5px; font-weight: 600; color: var(--ink-soft);;
}
/* Segmented control for the 3-state dev-status selector. A genuinely distinct pattern
   (one control, mutually-exclusive options), but aligned to the shared button system:
   the system radius (8px), the secondary's small font/weight, and the primary accent for
   the active segment — so it reads as the same family, not a one-off. */
.uow-seg {
  display: inline-flex; border: 1px solid var(--line); border-radius: 8px; overflow: hidden;
  background: var(--paper);
}
.uow-seg-btn {
  font-size: 12px; font-weight: 600; padding: 5px 11px;
  border: none; border-right: 1px solid var(--line); background: transparent;
  color: var(--ink-soft); cursor: pointer; transition: background .12s var(--ease), color .12s var(--ease);
}
.uow-seg-btn:last-child { border-right: none; }
.uow-seg-btn:hover { background: var(--line-soft); color: var(--ink); }
.uow-seg-btn.active { background: var(--accent); color: #fff; font-weight: 700; }

.uow-branch-val {
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 12px; color: var(--ink); background: var(--accent-wash);
  padding: 2px 8px; border-radius: 5px; border: 1px solid #e5c9bd;
}
.uow-branch-none { font-size: 12px; color: var(--ink-faint); font-style: italic; }

/* AI history list */
.uow-history { margin-top: 6px; }
.uow-history-h {
  font-size: 10px; font-weight: 800; letter-spacing: .07em; text-transform: uppercase;
  color: var(--ink-faint); margin: 0 0 6px;
}
.uow-history-empty { font-size: 12px; color: var(--ink-faint); font-style: italic; margin: 0; }
.uow-history-list { display: flex; flex-direction: column; gap: 4px; }
.uow-history-row {
  display: grid; grid-template-columns: auto 80px 1fr; gap: 8px; align-items: baseline;
  font-size: 11.5px; padding: 5px 8px; border-radius: 6px;
  background: var(--paper); border: 1px solid var(--line-soft);
}
.uow-hist-ts {
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 10.5px; color: var(--ink-faint); white-space: nowrap;
}
.uow-hist-kind {
  font-size: 10px; font-weight: 700; letter-spacing: .04em; text-transform: uppercase;
  color: var(--accent-ink); background: var(--accent-wash);
  padding: 1px 5px; border-radius: 4px; white-space: nowrap; text-align: center;
}
.uow-hist-text { color: var(--ink); line-height: 1.4; }

/* NEEDS YOU queue */
.needs-list { display: flex; flex-direction: column; gap: 6px; }
.needs-item {
  display: flex; align-items: flex-start; gap: 8px; text-align: left;
  border: 1px solid rgba(202,138,4,0.3); background: rgba(202,138,4,0.08); border-radius: 9px;
  padding: 9px 10px; cursor: pointer; font-size: 12.5px; color: var(--ink); line-height: 1.35;
}
.needs-item:hover { border-color: var(--accent); }
.needs-dot { flex: none; width: 8px; height: 8px; border-radius: 50%; margin-top: 4px; }
.needs-dot.warn { background: #d9a441; }
.needs-q { display: block; }
.needs-who { display: block; margin-top: 2px; font-size: 11px; color: var(--ink-faint); font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
.needs-empty { font-size: 12.5px; color: var(--ink-faint); font-style: italic; margin: 0; }

/* Governed Development REVIEW card (a run paused at AwaitingReview: test-tamper etc.). Amber,
   like the clarification card, but with the three explicit decision actions. */
.uow-review-card {
  border: 1px solid rgba(202,138,4,0.45); background: rgba(202,138,4,0.10); border-radius: 10px;
  padding: 11px 12px; display: flex; flex-direction: column; gap: 8px;
}
.uow-review-head { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
.uow-review-badge {
  flex: none; font-size: 10px; font-weight: 800; letter-spacing: 0.04em; text-transform: uppercase;
  color: #7a5b00; background: rgba(202,138,4,0.22); border-radius: 6px; padding: 2px 7px;
}
.uow-review-rule { font-size: 12px; font-weight: 700; color: var(--ink); line-height: 1.35; }
.uow-review-stopped { font-size: 12.5px; color: var(--ink); margin: 0; line-height: 1.4; }
.uow-review-context {
  font-size: 11px; color: var(--ink-faint); margin: 0; line-height: 1.35;
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace; word-break: break-word;
}
.uow-review-suggestions { margin: 0; padding-left: 16px; display: flex; flex-direction: column; gap: 3px; }
.uow-review-suggestions li { font-size: 12px; color: var(--ink-faint); line-height: 1.35; }
.uow-review-input {
  width: 100%; box-sizing: border-box; resize: vertical; border-radius: 8px;
  border: 1px solid var(--line); padding: 7px 9px; font-size: 12.5px; color: var(--ink);
  /* Dark field treatment (matches the global textarea/input rule ~4697) — the previous
     near-white background rendered near-white text on a near-white field (illegible). */
  background: #11100f; font-family: inherit;
}
.uow-review-actions { display: flex; gap: 7px; flex-wrap: wrap; }
.uow-review-actions button { font-size: 12px; }
.uow-review-status { font-size: 11.5px; color: var(--ink-faint); font-style: italic; margin: 0; }
.uow-review-chat-log {
  display: flex; flex-direction: column; gap: 5px; max-height: 180px; overflow-y: auto;
  padding: 6px; border-radius: 8px; background: var(--paper);
}
.uow-review-msg { font-size: 12px; line-height: 1.4; padding: 5px 8px; border-radius: 7px; white-space: pre-wrap; }
.uow-review-msg.user { background: rgba(202,138,4,0.14); color: var(--ink); align-self: flex-end; max-width: 88%; }
/* AI bubble: a subtle amber-wash dark surface (NOT white) so it stays legible on the dark ground. */
.uow-review-msg.ai { background: var(--surface); border: 1px solid var(--line); color: var(--ink); align-self: flex-start; max-width: 88%; }
.uow-review-chat { display: flex; gap: 6px; align-items: flex-end; }
.uow-review-chat-input {
  flex: 1; box-sizing: border-box; resize: vertical; border-radius: 8px; border: 1px solid var(--line);
  padding: 6px 8px; font-size: 12px; color: var(--ink); background: #11100f; font-family: inherit;
}
.uow-review-ask { flex: none; font-size: 12px; }

/* Soft-context settings editors (#112): product brief + operating principles + memory. Dark, to
   match the other per-project settings cards (.tier-map-editor et al.). */
.soft-ctx-card {
  border: 1px solid var(--line); border-radius: var(--r-md); padding: 14px 16px; margin: 8px 0;
  display: flex; flex-direction: column; gap: 9px; background: var(--surface);
}
.soft-ctx-title { font-size: 14px; font-weight: 600; color: var(--ink); margin: 0; }
.soft-ctx-sub { font-size: 12px; color: var(--ink-soft); margin: 0; line-height: 1.4; }
.soft-ctx-brief {
  width: 100%; box-sizing: border-box; resize: vertical; border-radius: 6px; border: 1px solid var(--line);
  padding: 8px 10px; font-size: 12.5px; color: var(--ink); background: #11100f;
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace; line-height: 1.45;
}
.op-list { display: flex; flex-direction: column; gap: 4px; max-height: 320px; overflow-y: auto; padding-right: 3px; }
.op-row {
  display: flex; align-items: flex-start; gap: 8px; padding: 6px 8px; border-radius: 7px;
  border: 1px solid var(--line); font-size: 12.5px; color: var(--ink-soft); line-height: 1.4; cursor: pointer;
}
.op-row.on { color: var(--ink); border-color: rgba(34,197,94,0.35); background: rgba(34,197,94,0.08); }
.op-row input { margin-top: 2px; flex: none; }
.op-text { display: block; }
.op-add { display: flex; gap: 6px; align-items: center; }
.op-add-input {
  flex: 1; box-sizing: border-box; border-radius: 6px; border: 1px solid var(--line);
  padding: 6px 9px; font-size: 12.5px; color: var(--ink); background: #11100f; font-family: inherit;
}
/* Work hierarchy (design-page) drag-and-drop schema builder. */
.hier-palette { display: flex; flex-wrap: wrap; gap: 6px; margin: 6px 0 4px; }
.hier-chip {
  display: inline-flex; align-items: center; gap: 5px; font-size: 12px; font-weight: 600;
  color: var(--ink); background: var(--line-soft); border: 1px solid var(--line);
  border-radius: 6px; padding: 3px 9px; user-select: none;
}
.hier-palette-chip { cursor: grab; }
.hier-palette-chip:active { cursor: grabbing; }
.hier-add { display: flex; gap: 8px; margin: 4px 0 10px; }
.hier-types { display: flex; flex-direction: column; gap: 8px; max-height: 360px; overflow-y: auto; padding-right: 3px; }
.hier-type-card { border: 1px solid var(--line); border-radius: 8px; padding: 8px 10px; background: #11100f; }
.hier-type-head { display: flex; align-items: center; gap: 10px; }
.hier-type-head .hier-chip { cursor: grab; }
.hier-root-toggle { display: inline-flex; align-items: center; gap: 4px; font-size: 11.5px; color: var(--ink-soft); margin-left: auto; }
.hier-remove, .hier-chip-x {
  border: none; background: transparent; color: var(--ink-faint); cursor: pointer;
  font-size: 12px; line-height: 1; padding: 0 2px;
}
.hier-remove:hover, .hier-chip-x:hover { color: #f87171; }
.hier-children {
  display: flex; flex-wrap: wrap; align-items: center; gap: 6px; margin-top: 8px;
  border: 1px dashed var(--line); border-radius: 6px; padding: 6px 8px; min-height: 30px;
}
.hier-children-label { font-size: 11px; color: var(--ink-faint); text-transform: uppercase; letter-spacing: 0.04em; }
.hier-child-chip { background: rgba(202,138,4,0.14); border-color: rgba(202,138,4,0.35); }
.hier-drop-hint { font-size: 11px; color: var(--ink-faint); font-style: italic; margin-left: auto; }
/* Project memory (Layer 3) curation list. */
.mem-badge {
  margin-left: 8px; font-size: 10.5px; font-weight: 700; color: #fbbf24;
  background: rgba(202,138,4,0.18); border-radius: 6px; padding: 1px 7px;
}
.mem-empty { font-style: italic; }
.mem-list { display: flex; flex-direction: column; gap: 5px; max-height: 300px; overflow-y: auto; padding-right: 3px; }
.mem-row {
  display: flex; align-items: flex-start; justify-content: space-between; gap: 8px;
  border: 1px solid var(--line); border-radius: 8px; padding: 7px 9px;
}
.mem-row.mem-proposed { border-color: rgba(202,138,4,0.45); background: rgba(202,138,4,0.10); }
.mem-row.mem-archived { opacity: 0.5; }
.mem-row-main { display: flex; flex-wrap: wrap; align-items: baseline; gap: 6px; flex: 1; min-width: 0; }
.mem-kind {
  flex: none; font-size: 9.5px; font-weight: 800; text-transform: uppercase; letter-spacing: 0.03em;
  color: var(--ink-faint); border: 1px solid var(--line); border-radius: 5px; padding: 1px 5px;
}
.mem-text {
  font-size: 12.5px; color: var(--ink); line-height: 1.4; word-break: break-word;
  display: -webkit-box; -webkit-line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden;
}
.mem-clickable { cursor: pointer; border-radius: 6px; }
.mem-clickable:hover .mem-text { color: var(--accent); }
.mem-src { font-size: 10.5px; color: var(--ink-faint); font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
.mem-actions { flex: none; display: flex; gap: 5px; }
.mem-btn {
  font-size: 11px; padding: 3px 9px; border-radius: 6px; border: 1px solid var(--line);
  background: var(--line-soft); color: var(--ink); cursor: pointer;
}
.mem-btn:hover { border-color: var(--accent); }
.mem-del:hover { border-color: #dc2626; color: #f87171; }
.mem-add { display: flex; gap: 6px; align-items: center; margin-top: 4px; }
.mem-kind-select {
  flex: none; border-radius: 6px; border: 1px solid var(--line); padding: 6px 8px;
  font-size: 12px; color: var(--ink); background: #11100f;
}
/* Inside .mem-edit-modal (a column flex), a bare <select> stretches to the full modal
   width by default (align-items:stretch); it should size to content like the button row. */
.mem-edit-modal select { align-self: flex-start; }
/* Project-memory view/edit modal (reuses .rule-modal-overlay + .rule-modal). */
.mem-edit-modal { max-width: 520px; display: flex; flex-direction: column; gap: 10px; }
.mem-edit-text {
  width: 100%; box-sizing: border-box; resize: vertical; border-radius: 6px; border: 1px solid var(--line);
  padding: 8px 10px; font-size: 13px; color: var(--ink); background: #11100f; line-height: 1.5;
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
}
.mem-edit-actions { display: flex; gap: 8px; justify-content: flex-end; }
/* "+ Add to learnings" affordance on chat AI replies (#112). */
.chat-add-learning {
  align-self: flex-start; margin-top: 6px; background: none; border: none; padding: 0;
  font-size: 11px; color: #2563eb; cursor: pointer; opacity: 0.7;
}
.chat-add-learning:hover { opacity: 1; text-decoration: underline; }

/* AskUserQuestion-style structured clarification card (reusable). */
.clarify-q-card {
  border: 1px solid rgba(202,138,4,0.3); background: rgba(202,138,4,0.08); border-radius: 10px;
  padding: 11px 12px; display: flex; flex-direction: column; gap: 9px;
}
.clarify-q-question { font-size: 13px; font-weight: 700; color: var(--ink); margin: 0; line-height: 1.4; }
.clarify-q-addressee { font-size: 11px; color: var(--ink-faint); margin: -4px 0 0; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
.clarify-q-options { display: flex; flex-direction: column; gap: 6px; }
.clarify-q-option {
  display: flex; align-items: flex-start; gap: 8px; cursor: pointer;
  border: 1px solid var(--line); background: var(--surface); border-radius: 8px; padding: 8px 9px;
}
.clarify-q-option:hover { border-color: var(--accent); }
.clarify-q-option.on { border-color: var(--accent); box-shadow: 0 0 0 2px var(--accent-wash); }
.clarify-q-option input { margin-top: 2px; flex: none; }
.clarify-q-option-body { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
.clarify-q-option-label { font-size: 12.5px; font-weight: 600; color: var(--ink); }
.clarify-q-option-desc { font-size: 11.5px; color: var(--ink-soft); line-height: 1.35; }
.clarify-q-other { display: flex; flex-direction: column; gap: 4px; }
.clarify-q-other-label { font-size: 11px; font-weight: 700; letter-spacing: .04em; color: var(--ink-faint); }
.clarify-q-other-input {
  font: inherit; font-size: 12.5px; border: 1px solid var(--line); border-radius: 8px;
  padding: 7px 9px; resize: vertical; background: var(--surface); color: var(--ink);
}
.clarify-q-other-input:focus { outline: none; border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-wash); }
/* Submit row: button + Bombe submitting indicator on one baseline. */
.clarify-q-submit-row { display: flex; gap: 10px; align-items: center; }
.authoring-clarify { margin: 10px 0; }
.needs-you { margin: 14px 0 4px; }

/* Center stage */
.cockpit-stage { display: flex; flex-direction: column; min-width: 0; padding: 14px 18px; background: var(--page-tint); }
.stage-tabs { display: flex; gap: 6px; margin-bottom: 14px; }
.stage-tab {
  font-size: 10.5px; font-weight: 700; letter-spacing: .05em; color: var(--ink-faint);
  padding: 4px 10px; border-radius: 6px; background: var(--surface);
}
.stage-tab.on { background: var(--accent); color: #fff; }
.stage-panel { flex: 1; overflow-y: auto; }

.panel-h { font-size: 18px; font-weight: 700; color: var(--ink); margin: 0 0 4px; }
.panel-sub { font-size: 13.5px; color: var(--ink-soft); line-height: 1.5; margin: 0 0 16px; max-width: 60ch; }
.panel-sub.blocked { color: #b0432e; }

/* Executing panel */
.exec-agents { display: flex; flex-direction: column; gap: 10px; }
.exec-agent { border: 1px solid var(--line); border-left: 3px solid var(--ink-faint); background: var(--surface); border-radius: 9px; padding: 11px 13px; }
.exec-agent.gated { border-left-color: #2f8f5b; }
.exec-agent.exec { border-left-color: #2f5f9e; }
.exec-agent.pending { border-left-color: var(--ink-faint); }
.exec-agent-head { display: flex; align-items: center; gap: 10px; }
.exec-role { font-weight: 700; font-size: 13px; color: var(--ink); }
.exec-state { font-size: 11px; font-weight: 700; letter-spacing: .04em; text-transform: uppercase; color: var(--ink-faint); font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
.exec-agent.gated .exec-state { color: #2f8f5b; }
.exec-agent.exec .exec-state { color: #2f5f9e; }
.exec-note { font-size: 12.5px; color: var(--ink-soft); margin: 5px 0 0; line-height: 1.4; }
/* Gate activity: the two layers named consistently and distinctly. */
.gate-activity { margin-top: 18px; }
.gate-activity-h { font-size: 11px; font-weight: 700; letter-spacing: .05em; color: var(--ink-faint); margin: 0 0 8px; }
.gate-event { display: flex; gap: 11px; align-items: flex-start; padding: 10px 0; border-top: 1px solid var(--line-soft); }
.gate-layer { flex: none; font-size: 10px; font-weight: 700; letter-spacing: .03em; padding: 3px 8px; border-radius: 5px; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; white-space: nowrap; }
.gate-layer.l1 { background: rgba(176,67,46,0.18); color: #f87171; }   /* deny-before-execute */
.gate-layer.l2 { background: rgba(202,138,4,0.15); color: #fbbf24; }   /* post-task bounce */
.gate-event-text { font-size: 12.5px; color: var(--ink-soft); line-height: 1.45; margin: 0; }
.gate-rule { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11.5px; font-weight: 700; color: var(--ink); }

/* Done / provenance panel */
.prov-line { display: flex; gap: 12px; padding: 8px 0; border-bottom: 1px solid var(--line-soft); font-size: 13px; }
.prov-k { flex: none; width: 100px; color: var(--ink-faint); font-weight: 600; }
.prov-v { color: var(--ink); }

/* Blocked panel */
.blocked-reason { font-size: 13px; color: var(--ink-soft); line-height: 1.5; max-width: 60ch; background: rgba(176,67,46,0.12); border: 1px solid rgba(176,67,46,0.30); border-radius: 9px; padding: 12px 14px; }

/* Status strip (always visible under the stage) */
.status-strip { margin-top: 12px; border-top: 1px solid var(--line); padding-top: 12px; display: flex; align-items: center; gap: 16px; flex-wrap: wrap; }
.strip-fleet { display: flex; align-items: center; gap: 8px; }
.fleet-pill { display: inline-flex; align-items: center; gap: 7px; border: 1px solid var(--line); border-radius: 20px; padding: 4px 11px; background: var(--surface); }
.fleet-pill.gated { border-color: rgba(22,163,74,0.40); background: rgba(22,163,74,0.12); }
.fleet-pill.exec { border-color: #c2d4ec; background: #eef4fb; }
.fleet-role { font-size: 12.5px; font-weight: 600; color: var(--ink); }
.fleet-state { font-size: 10.5px; text-transform: uppercase; letter-spacing: .04em; color: var(--ink-faint); font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
.fleet-pill.gated .fleet-state { color: #2f8f5b; }
.fleet-pill.exec .fleet-state { color: #2f5f9e; }
.fleet-arrow { color: var(--ink-faint); font-size: 13px; }
.strip-gates { display: flex; gap: 12px; margin-left: auto; }
.gate-tally { font-size: 11.5px; color: var(--ink-soft); font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
.gate-num { font-weight: 700; color: var(--accent-ink); }

/* Inspector */
.inspector-hint { font-size: 12px; color: var(--ink-faint); line-height: 1.4; margin: 0 0 12px; }
.rule-list { display: flex; flex-wrap: wrap; gap: 5px; margin-bottom: 14px; }
.rule-chip {
  border: 1px solid var(--line); background: var(--surface); color: var(--ink-soft);
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 10.5px;
  padding: 4px 8px; border-radius: 6px; cursor: pointer;
}
.rule-chip:hover { border-color: var(--ink-faint); }
.rule-chip.sel { border-color: var(--accent); background: var(--accent-wash); color: var(--accent-ink); }
.rule-detail { border-top: 1px solid var(--line); padding-top: 12px; }
.rule-id { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 13px; font-weight: 700; color: var(--ink); margin: 0 0 6px; }
.rule-enforce { display: flex; align-items: center; gap: 7px; font-size: 12px; color: #2f8f5b; font-weight: 600; margin: 0 0 12px; }
.enforce-dot { width: 8px; height: 8px; border-radius: 50%; background: #2f8f5b; }
.rule-label { font-size: 10.5px; font-weight: 700; letter-spacing: .05em; color: var(--ink-faint); margin: 10px 0 4px; }
.rule-statement { font-size: 12.5px; color: var(--ink); line-height: 1.5; margin: 0; }

/* Cockpit loading / error / empty notice (shown while the BFF fetch resolves). */
.cockpit-notice {
  flex: 1; display: flex; flex-direction: column;
  align-items: center; justify-content: center; gap: 8px; text-align: center;
  padding: 40px; background: transparent;
}

/* Cockpit internal nav: control surface vs routines (both architect tools). Nine tabs +
   the usage meter don't fit ~1000px; scroll horizontally rather than overflow/clip. */
.cockpit-nav { display: flex; gap: 4px; padding: 7px 16px; background: var(--paper); border-bottom: 1px solid var(--line); overflow-x: auto; }
.cockpit-nav-tab {
  border: none; background: transparent; color: var(--ink-soft);
  font-size: 12.5px; font-weight: 700; padding: 5px 13px; border-radius: 7px; cursor: pointer;
}
.cockpit-nav-tab:hover { color: var(--ink); }
.cockpit-nav-tab.on { background: var(--surface); color: var(--ink); box-shadow: var(--shadow-card); }

/* The bar over the project menu and every console: Back, the breadcrumb, the usage meter (#1253).
   The breadcrumb gives way first, and in it the project name: it ends in an ellipsis, and the other
   names stay whole until nothing is left of it. */
.top-bar {
  display: flex; align-items: center; gap: 12px; flex: none; min-height: 44px; padding: 7px 16px;
  background: #1a1917; border-bottom: 2px solid var(--line);
}
.top-bar-back { flex: none; }
.top-bar-crumbs { display: flex; align-items: center; gap: 8px; min-width: 0; font-size: 13px; }
.top-bar-crumb, .top-bar-here { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.top-bar-crumb {
  border: none; background: transparent; padding: 3px 2px; cursor: pointer; font: inherit;
  color: var(--ink-soft); text-decoration: underline; text-underline-offset: 3px;
}
.top-bar-crumb[data-control="crumb-project"] { flex-shrink: 1000000; }
.top-bar-crumb:hover { color: var(--ink); }
.top-bar-here { color: var(--ink); font-weight: 700; }
.top-bar-slash { flex: none; color: var(--ink-faint); }

/* The right end of the bar: the run chip (#1514) and the usage meter. */
.top-bar-end { display: flex; align-items: center; gap: 10px; flex: none; margin-left: auto; max-width: 60%; min-width: 0; }
.run-chip-place { min-width: 0; }
.run-chip {
  display: block; max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
  border: 1px solid var(--line); border-radius: 999px; background: var(--surface); color: var(--ink);
  padding: 4px 11px; font-size: 11.5px; font-weight: 700; font-variant-numeric: tabular-nums; cursor: pointer;
}
.run-chip:hover, .run-chip:focus-visible { border-color: var(--accent); }
.run-chip-waits { border-color: var(--accent); }
.run-status-place:focus { outline: none; }

/* The project menu: one column of large buttons. */
.project-menu {
  width: 480px; max-width: 92%; margin: 0 auto; padding: min(7vh, 60px) 0 24px;
  display: flex; flex-direction: column; gap: 8px;
}
.project-menu .h1 { margin: 0 0 8px; overflow-wrap: anywhere; }
.project-menu-entry {
  display: flex; align-items: center; gap: 12px; text-align: left; cursor: pointer;
  border: 1px solid var(--line); border-radius: 8px; background: var(--surface); color: var(--ink);
  padding: 12px 16px; font-size: 14px; font-weight: 700;
}
.project-menu-entry small { margin-left: auto; font-size: 12px; font-weight: 500; color: var(--ink-soft); }
.project-menu-entry:hover, .project-menu-entry:focus-visible { border-color: var(--accent); }
.project-menu-entry:disabled { cursor: default; opacity: .7; border-color: var(--line); }

/* Cumulative LLM usage meter — pinned to the right of the cockpit nav. Observability only. */
.usage-meter-wrap { margin-left: auto; position: relative; }
.usage-meter {
  display: inline-flex; align-items: center; gap: 5px;
  border: 1px solid var(--line); background: var(--surface); color: var(--ink-soft);
  font-size: 11.5px; font-weight: 700; padding: 4px 10px; border-radius: 999px; cursor: pointer;
  font-variant-numeric: tabular-nums;
}
.usage-meter-loading { margin-left: auto; opacity: .7; }
.usage-meter:hover { color: var(--ink); border-color: var(--ink-faint); }
.usage-num { color: var(--ink); }
.usage-unit { color: var(--ink-faint); font-weight: 600; font-size: 10.5px; }
.usage-sep { color: var(--ink-faint); }
.usage-dim { color: var(--ink-faint); font-weight: 600; font-size: 11.5px; }
/* Amber rate-limited badge: distinct from the normal readout so it can't be missed. */
.usage-meter-rl {
  margin-left: auto;
  display: inline-flex; align-items: center; gap: 6px;
  border: 1px solid rgba(202,138,4,0.50); background: rgba(202,138,4,0.14); color: #fbbf24;
  font-size: 11.5px; font-weight: 800; padding: 4px 11px; border-radius: 999px;
}
.usage-rl-dot {
  width: 7px; height: 7px; border-radius: 50%; background: #d97a06;
  animation: usage-rl-pulse 1.1s ease-in-out infinite;
}
@keyframes usage-rl-pulse { 0%,100% { opacity: 1; } 50% { opacity: .35; } }
/* By-model breakdown dropdown. */
.usage-breakdown {
  position: absolute; right: 0; top: calc(100% + 6px); z-index: 50;
  background: var(--surface); border: 1px solid var(--line); border-radius: 9px;
  box-shadow: var(--shadow-card); padding: 8px; min-width: 280px;
}
.usage-breakdown-empty { font-size: 12px; color: var(--ink-faint); padding: 4px 6px; }
.usage-breakdown-table { width: 100%; border-collapse: collapse; font-size: 11.5px; font-variant-numeric: tabular-nums; }
.usage-breakdown-table th { text-align: left; color: var(--ink-faint); font-weight: 700; padding: 3px 6px; border-bottom: 1px solid var(--line); }
.usage-breakdown-table td { color: var(--ink-soft); padding: 3px 6px; border-bottom: 1px solid var(--line-soft); }
.usage-breakdown-table .usage-r { text-align: right; }

/* overflow-x MUST be visible (not hidden/auto/clip) so that position:fixed children
   (modals, overlays) resolve against the viewport rather than this scroll container.
   In WebKit-based webviews (wry), setting overflow-x:hidden on a scrolling ancestor
   makes position:fixed resolve against that ancestor — the root cause of "modal opens
   mid-page instead of viewport-centered".  Use clip-path or scrollbar-gutter to
   suppress unwanted horizontal scroll instead of overflow-x:hidden. */
/* The single page-filling layer present on EVERY cockpit page. It carries the one
   --page-tint over the Bombe. Anything nested inside it (e.g. .govdev-main) must stay
   transparent so the tint never stacks. */
.cockpit-scroll { flex: 1; overflow-y: auto; overflow-x: clip; min-width: 0; min-height: 0; background: var(--page-tint); }
.cockpit-notice-title { font-size: 18px; font-weight: 700; color: var(--ink); margin: 0; }
.cockpit-notice-body { font-size: 13.5px; color: var(--ink-soft); margin: 0; max-width: 44ch; line-height: 1.5; }

/* Run control + live governed run (Phase 3 execution). */
.btn-run {
  border: none; background: var(--accent); color: #fff;
  font-size: 13px; font-weight: 700; padding: 9px 16px; border-radius: 8px;
  cursor: pointer; margin-bottom: 14px;
  transition: background .15s var(--ease);
}
.btn-run:hover { background: var(--accent-ink); }
.btn-run:disabled { background: var(--line); color: var(--ink-faint); cursor: not-allowed; }
/* A button switched off with aria-disabled (it keeps focus and hover so it can say why) looks
   exactly like a disabled one: same colours, not-allowed cursor, no hover or press change. */
.btn-run[aria-disabled="true"], .btn-run[aria-disabled="true"]:hover {
  background: var(--line); color: var(--ink-faint); cursor: not-allowed;
}
/* A resume plan the server refused (#892): Start stays, switched off with aria-disabled so it can
   say why, and looks like the same button disabled. */
.scan-resume-start-refused[aria-disabled="true"], .scan-resume-start-refused:disabled {
  background: var(--line); color: var(--ink-faint); cursor: not-allowed;
}
/* In a button row, drop btn-run's standalone bottom margin so it aligns with the
   secondary buttons beside it (the margin is for standalone primary buttons). */
.findings-toolbar { align-items: center; }
.findings-toolbar .btn-run { margin-bottom: 0; }
/* Normalize control heights: .btn-restart/.btn-edit-sm are a size smaller everywhere else,
   which reads as mismatched next to .btn-run in this toolbar specifically. */
.findings-toolbar .btn-restart, .findings-toolbar .btn-edit-sm { padding: 9px 16px; font-size: 13px; }
/* The "Open" primary in a project card sits in a center-aligned action row beside the
   Export/Delete secondaries. Drop the standalone bottom margin and match their padding
   so all three buttons share the same baseline/height. */
.pg-card-actions .btn-run { margin-bottom: 0; padding: 8px 16px; }
/* Secondary button that MATCHES .btn-run's geometry (same padding/font/radius) so a
   primary + secondary pair in a modal/action row are balanced, not mismatched sizes.
   `.danger` tints the hover red for destructive actions (e.g. Set up a new inspection). */
.btn-secondary {
  border: 1px solid var(--line); background: var(--surface); color: var(--ink);
  font-size: 13px; font-weight: 700; padding: 9px 16px; border-radius: 8px;
  cursor: pointer; transition: border-color .15s var(--ease), color .15s var(--ease);
}
.btn-secondary:hover:not(:disabled) { border-color: var(--accent); color: var(--accent-ink); }
.btn-secondary.danger:hover { border-color: #c0392b; color: #c0392b; }
.btn-secondary:disabled { opacity: .45; cursor: not-allowed; }
/* Stop control for an in-flight run/send. Matches .btn-secondary geometry but reads as a
   cancel affordance: a muted red outline that warms on hover. Used by the live-run Stop,
   the audit Stop, and the story-authoring Send's Stop. */
.btn-stop {
  border: 1px solid #d9b3ad; background: var(--surface); color: #c0392b;
  font-size: 13px; font-weight: 700; padding: 9px 16px; border-radius: 8px;
  cursor: pointer; transition: border-color .15s var(--ease), background .15s var(--ease);
}
.btn-stop:hover:not(:disabled) { border-color: #c0392b; background: rgba(220,38,38,0.14); }
.btn-stop:disabled { opacity: .45; cursor: not-allowed; }
/* "+N" chip on a findings "type" cell: N other rule ids the server merged into this row
   (also_matches). Muted so it reads as a secondary annotation, not a second rule. */
.finding-also-count { color: var(--accent); font-weight: 700; font-size: 11px; cursor: help; }
/* Action row for the "leave onboarding?" confirm dialog: Cancel + Leave anyway. */
.onboard-leave-actions { display: flex; align-items: center; gap: 8px; justify-content: flex-end; margin-top: 16px; }
/* Drop btn-run's standalone bottom margin so the primary lines up with the secondary. */
.onboard-leave-actions .btn-run { margin-bottom: 0; }
/* The button that throws work away stands at the other end of the row. */
.onboard-leave-actions .onboard-leave-apart { margin-right: auto; }
/* Pre-audit cost estimate card: the price of the configured scan, before running it. */
.audit-cost { margin: 12px 0 4px; padding: 12px 14px; border: 1px solid var(--line); border-radius: 10px; background: var(--surface); }
.audit-cost-main { display: flex; align-items: baseline; gap: 10px; flex-wrap: wrap; }
.audit-cost-label { font-size: 12px; font-weight: 600; color: var(--ink-soft); text-transform: uppercase; letter-spacing: .04em; }
.audit-cost-val { font-size: 22px; font-weight: 800; color: var(--ink); }
.audit-cost-meta { font-size: 12px; color: var(--ink-faint); }
.audit-cost-note { margin: 6px 0 0; font-size: 12px; line-height: 1.5; color: var(--ink-faint); }
.audit-cost-basis { margin: 2px 0 0; font-size: 12px; line-height: 1.5; color: var(--ink-faint); }
/* Deep-tier callout inside the cost note: amber + bold so the priciest option reads as a
   deliberate, expensive choice that's already baked into the figure above it. */
.audit-cost-deep-note { color: #854d0e; font-weight: 600; }
.live-run { border: 1px solid var(--line); border-radius: 11px; background: var(--surface); padding: 14px 16px; }
.live-run-head { display: flex; align-items: center; gap: 12px; margin-bottom: 4px; }
.live-run-title { font-size: 15px; font-weight: 700; color: var(--ink); }
.live-run-status { font-size: 11px; font-weight: 700; letter-spacing: .04em; padding: 3px 9px; border-radius: 6px; }
.live-events { display: flex; flex-direction: column; gap: 9px; margin-top: 12px; }
.live-event { border-left: 3px solid var(--ink-faint); border-radius: 0 8px 8px 0; background: var(--surface); padding: 9px 12px; }
.live-event.deny { border-left-color: #b0432e; background: rgba(176,67,46,0.14); }
.live-event.allow { border-left-color: #2f8f5b; background: rgba(22,163,74,0.10); }
.live-event.info { border-left-color: var(--ink-faint); background: var(--surface); }
.live-event.info .live-event-verdict { color: var(--ink-soft); }
.live-event.revise { border-left-color: #c08a2e; background: rgba(192,138,46,0.14); }
.live-event.revise .live-event-verdict { color: #b07d22; }
.live-event.delegate { border-left-color: #5b6fb0; background: rgba(91,111,176,0.12); }
.live-event.delegate .live-event-verdict { color: #4a5da0; }
.live-event.tier { border-left-color: #7a5bb0; background: rgba(122,91,176,0.12); }
.live-event.tier .live-event-verdict { color: #6a4aa0; }
.live-events-caption { font-size: 11.5px; color: var(--ink-faint); margin: 6px 0 0; }
.live-run-mode { font-size: 10.5px; font-weight: 700; letter-spacing: .03em; padding: 3px 8px; border-radius: 6px; background: var(--accent-wash); color: var(--accent-ink); font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
.live-event-head { display: flex; align-items: center; gap: 9px; margin-bottom: 3px; }
.live-event-verdict { font-size: 10.5px; font-weight: 700; letter-spacing: .05em; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
.live-event.deny .live-event-verdict { color: #b0432e; }
.live-event.allow .live-event-verdict { color: #2f8f5b; }
.live-event-rule { font-size: 11px; font-weight: 700; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; color: var(--ink); }
.live-event-detail { font-size: 12.5px; color: var(--ink-soft); line-height: 1.45; margin: 0; }
.live-events-empty { font-size: 12.5px; color: var(--ink-faint); font-style: italic; margin: 0; }

/* Clarify-bridge composer + thread (Phase 4). */
.clarify { margin-top: 22px; border-top: 1px solid var(--line); padding-top: 16px; }
.clarify-h { font-size: 15px; font-weight: 700; color: var(--ink); margin: 0 0 4px; }
.clarify-q {
  width: 100%; box-sizing: border-box; margin-top: 8px;
  border: 1px solid var(--line); border-radius: 9px; padding: 10px 12px;
  font: inherit; font-size: 13.5px; color: var(--ink); resize: vertical; background: var(--surface);
}
.clarify-q:focus { outline: none; border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-wash); }
.clarify-label { font-size: 11px; font-weight: 700; letter-spacing: .05em; color: var(--ink-faint); margin: 12px 0 6px; }
.clarify-addressees { display: flex; flex-wrap: wrap; gap: 6px; align-items: center; margin-bottom: 12px; }
.addressee-chip {
  border: 1px solid var(--line); background: var(--surface); color: var(--ink-soft);
  font-size: 12.5px; font-weight: 600; padding: 5px 11px; border-radius: 20px; cursor: pointer;
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
}
.addressee-chip:hover { border-color: var(--ink-faint); }
.addressee-chip.sel { border-color: var(--accent); background: var(--accent-wash); color: var(--accent-ink); }
.addressee-input {
  border: 1px solid var(--line); background: var(--surface); color: var(--ink);
  font: inherit; font-size: 12.5px; padding: 5px 10px; border-radius: 8px; min-width: 160px;
}
.addressee-input:focus { outline: none; border-color: var(--accent); }
/* The findings-table "reason to ignore" box is a recorded justification — same treatment
   as .uow-waive-reason (a small labeled textarea), not a cramped single-line input. */
/* `.ignore-reason` went out with the two always-visible Queue textareas (design §9.2). The
   on-demand prompt that replaces them styles itself through `.queue-reason-prompt` below. */
.clarify-thread { display: flex; flex-direction: column; gap: 9px; margin-top: 14px; }
.clar-card { border: 1px solid var(--line); border-radius: 9px; padding: 10px 12px; background: var(--surface); }
.clar-card.open { border-left: 3px solid #d9a441; }
.clar-card.answered { border-left: 3px solid #2f8f5b; }
.clar-card-q { font-size: 13px; font-weight: 600; color: var(--ink); margin: 0 0 2px; line-height: 1.35; }
.clar-card-meta { font-size: 11.5px; color: var(--ink-faint); margin: 0 0 8px; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
.clar-answer-row { display: flex; gap: 8px; align-items: center; }
.clar-answer-row .addressee-input { flex: 1; }
.clar-answered { background: rgba(22,163,74,0.10); border-radius: 8px; padding: 8px 10px; }
.clar-answer-by { font-size: 11px; font-weight: 700; color: #2f8f5b; }
.clar-answer-text { font-size: 13px; color: var(--ink); margin: 3px 0 0; line-height: 1.4; }

/* Decomposition (Phase: story decomposition). */
.decompose { margin-top: 22px; border-top: 1px solid var(--line); padding-top: 16px; }
.proposed-list { display: flex; flex-direction: column; gap: 8px; margin-top: 12px; }
.proposed-child { display: flex; align-items: center; gap: 9px; }
.proposed-kind {
  flex: none; min-width: 42px; text-align: center; font-size: 10.5px; font-weight: 700;
  letter-spacing: .04em; padding: 4px 8px; border-radius: 6px; background: var(--accent-wash);
  color: var(--accent-ink); font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
}
.proposed-title { flex: 1; }
.children-list { margin-top: 14px; }
.child-row { display: flex; align-items: baseline; gap: 10px; padding: 6px 0; border-bottom: 1px solid var(--line-soft); }
.child-id { flex: none; font-size: 11.5px; font-weight: 700; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; color: var(--accent-ink); }
.child-title { font-size: 13px; color: var(--ink); }

/* Routine dashboard (third surface). */
.routines-page { max-width: 980px; }
/* Status-at-a-glance strip: count pills above the table that double as filters. */
.routine-status-strip { display: flex; flex-wrap: wrap; gap: 8px; margin: 18px 0 4px; }
.routine-stat-pill { display: inline-flex; align-items: center; gap: 6px; padding: 5px 12px; border: 1px solid var(--line); border-radius: 999px; background: var(--surface); color: var(--ink-soft); cursor: pointer; transition: border-color .15s var(--ease), background .15s var(--ease); }
.routine-stat-pill:hover { border-color: var(--accent); }
.routine-stat-pill.on { border-color: var(--accent); background: var(--accent-wash); color: var(--accent-ink); }
.routine-stat-n { font-weight: 800; font-size: 13px; }
.routine-stat-label { text-transform: uppercase; letter-spacing: .03em; font-size: 10.5px; }
.routine-stat-pill.blocked .routine-stat-n { color: #c0392b; }
.routine-stat-pill.blocked.on { border-color: #e3b7ac; background: rgba(192,57,43,0.1); color: #c0392b; }
.routine-stat-pill.due .routine-stat-n { color: var(--accent-ink); }
/* Next-fire subline in the schedule cell. */
.routine-next-fire { display: block; font-size: 11px; color: var(--ink-faint); margin-top: 2px; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
.routine-next-fire.due-soon { color: var(--accent-ink); font-weight: 600; }
.routine-table { margin-top: 14px; border: 1px solid var(--line); border-radius: 11px; overflow: hidden; background: var(--surface); }
.routine-row {
  display: grid; grid-template-columns: 2.4fr 1fr 1.4fr 1.4fr auto; gap: 14px;
  align-items: center; padding: 12px 16px; border-bottom: 1px solid var(--line-soft);
}
.routine-row:last-child { border-bottom: none; }
.routine-head { background: var(--paper); font-size: 11px; font-weight: 700; letter-spacing: .05em; color: var(--ink-faint); }
.routine-row.off { opacity: .55; }
.routine-name { display: flex; flex-direction: column; gap: 3px; }
.routine-title { font-size: 13.5px; font-weight: 600; color: var(--ink); }
/* Title + lifecycle status badge on one line (issue #43). */
.routine-title-row { display: flex; align-items: center; gap: 8px; }
.routine-status-badge {
  padding: 1px 7px; border-radius: 999px;
  font-size: 10px; font-weight: 700; letter-spacing: .03em;
  text-transform: uppercase; border: 1px solid var(--line);
  color: var(--ink-soft); background: var(--surface-2, transparent);
}
.routine-status-badge.idle { color: var(--ink-faint); }
.routine-status-badge.running {
  color: var(--accent-ink);
  background: color-mix(in srgb, var(--accent) 12%, transparent);
  border-color: color-mix(in srgb, var(--accent) 30%, transparent);
}
.routine-status-badge.done {
  color: #2f8f5b;
  background: color-mix(in srgb, #2f8f5b 12%, transparent);
  border-color: color-mix(in srgb, #2f8f5b 30%, transparent);
}
.routine-status-badge.failed, .routine-status-badge.blocked {
  color: #b4452f;
  background: color-mix(in srgb, #b4452f 12%, transparent);
  border-color: color-mix(in srgb, #b4452f 30%, transparent);
}
.routine-prompt { font-size: 12px; color: var(--ink-soft); line-height: 1.35; }
.routine-sched { font-size: 12.5px; color: var(--ink); font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
.routine-scope { font-size: 12px; color: var(--ink-soft); }
.routine-last { font-size: 12px; }
.routine-passed { color: #2f8f5b; font-weight: 600; }
.routine-never { color: var(--ink-faint); font-style: italic; }
/* An imported routine that hasn't been set up on this backend yet. */
.routine-needs-setup {
  margin-left: 8px; padding: 1px 7px; border-radius: 999px;
  font-size: 10.5px; font-weight: 700; letter-spacing: .02em;
  text-transform: uppercase;
  background: color-mix(in srgb, var(--accent) 14%, transparent);
  color: var(--accent-ink); border: 1px solid color-mix(in srgb, var(--accent) 30%, transparent);
}
.btn-setup { border-color: var(--accent); color: var(--accent-ink); font-weight: 700; }
/* Project group header in the routine table. Routines run globally; grouping is org only. */
.routine-group-head {
  grid-column: 1 / -1;
  padding: 14px 4px 6px; border-bottom: 1px solid var(--line); margin-bottom: 2px;
}
.routine-group-name {
  font-size: 11px; font-weight: 800; letter-spacing: .06em; text-transform: uppercase;
  color: var(--ink-faint);
}
.routine-actions { display: flex; gap: 6px; justify-content: flex-end; }
.btn-run-sm {
  border: none; background: var(--accent); color: #fff; font-size: 12px; font-weight: 600;
  padding: 5px 11px; border-radius: 8px; cursor: pointer;
}
.btn-run-sm:hover { background: var(--accent-ink); }
.routine-create { margin-top: 20px; border-top: 1px solid var(--line); padding-top: 16px; }
.routine-create-row { display: flex; gap: 8px; flex-wrap: wrap; margin-bottom: 8px; }
.routine-create-row .addressee-input { flex: 1; min-width: 140px; }
.routine-intent-input { width: 100%; box-sizing: border-box; margin: 8px 0; padding: 9px 11px; border: 1px solid var(--line); border-radius: 8px; font: inherit; font-size: 13px; resize: vertical; }
.routine-draft-row { display: flex; align-items: center; gap: 10px; margin-bottom: 8px; }
.routine-authored { font-size: 12px; color: var(--ink-soft); font-style: italic; }
.routine-prompt-input { width: 100%; box-sizing: border-box; margin-bottom: 10px; padding: 9px 11px; border: 1px solid var(--line); border-radius: 8px; font: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; line-height: 1.5; resize: vertical; }

/* Empty / edit states + row action buttons. */
.routine-empty { padding: 16px; font-size: 13px; color: var(--ink-soft); }
.routine-row.editing { background: var(--accent-wash); }
.btn-edit-sm {
  border: 1px solid var(--line); background: var(--surface); color: var(--ink); font-size: 12px; font-weight: 600;
  padding: 5px 11px; border-radius: 8px; cursor: pointer;
}
.btn-edit-sm:hover { border-color: var(--accent); color: var(--accent-ink); }
.btn-delete-sm {
  border: 1px solid var(--line); background: var(--surface); color: var(--ink-soft); font-size: 12px; font-weight: 600;
  padding: 5px 11px; border-radius: 7px; cursor: pointer;
}
.btn-delete-sm:hover { border-color: #c0392b; color: #c0392b; }
.btn-delete-sm.confirm { background: #c0392b; border-color: #c0392b; color: #fff; }

/* Structured schedule picker. */
.sched-picker { margin: 4px 0 12px; padding: 12px; border: 1px solid var(--line); border-radius: 10px; background: var(--surface); }
.sched-freq { display: flex; gap: 6px; flex-wrap: wrap; margin-bottom: 12px; }
.sched-freq-btn {
  border: 1px solid var(--line); background: var(--surface); color: var(--ink-soft); font-size: 12.5px; font-weight: 600;
  padding: 6px 14px; border-radius: 999px; cursor: pointer; transition: all .15s var(--ease);
}
.sched-freq-btn:hover { border-color: var(--accent); color: var(--accent-ink); }
.sched-freq-btn.on { background: var(--accent); border-color: var(--accent); color: #fff; }
.sched-detail { display: flex; flex-wrap: wrap; align-items: flex-end; gap: 16px; }
.sched-dow { display: flex; gap: 5px; flex-wrap: wrap; }
.sched-dow-btn {
  border: 1px solid var(--line); background: var(--surface); color: var(--ink-soft); font-size: 11.5px; font-weight: 600;
  width: 38px; padding: 6px 0; border-radius: 7px; cursor: pointer; text-align: center;
}
.sched-dow-btn:hover { border-color: var(--accent); }
.sched-dow-btn.on { background: var(--accent); border-color: var(--accent); color: #fff; }
.sched-field { display: flex; flex-direction: column; gap: 4px; }
.sched-field > span { font-size: 11px; font-weight: 700; letter-spacing: .04em; color: var(--ink-faint); text-transform: uppercase; }
.sched-field .addressee-input { flex: none; min-width: 0; }
.sched-num { width: 80px; }
.sched-scope-field { flex: 1; min-width: 200px; }
.sched-scope-hint { margin: -2px 0 12px; line-height: 1.5; }
.sched-preview { margin: 12px 0 0; font-size: 12.5px; color: var(--ink-soft); }
.sched-preview-val { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; color: var(--ink); font-weight: 600; }
.routine-save-row { display: flex; gap: 10px; align-items: center; }

/* ---- research chat bubble (floating overlay) ------------------------------ */
.chat-fab {
  /* A rounded SQUARE, not a SaaS-template circle FAB — reads as a tool affordance. */
  position: fixed; right: 22px; bottom: 22px; z-index: 1000;
  width: 46px; height: 46px; border-radius: var(--r-md);
  border: 1px solid var(--accent-ink);
  background: var(--accent); color: #fff; font-size: 19px; cursor: pointer;
  box-shadow: var(--shadow-card); transition: transform .15s var(--ease), background .15s var(--ease);
}
.chat-fab:hover { background: var(--accent-ink); transform: translateY(-1px); }
.chat-panel {
  position: fixed; right: 22px; bottom: 86px; z-index: 1000;
  width: 380px; max-width: calc(100vw - 44px); height: 520px; max-height: calc(100vh - 130px);
  display: flex; flex-direction: column;
  background: var(--surface); border: 1px solid var(--line); border-radius: var(--r-md);
  box-shadow: var(--shadow-pop); overflow: hidden;
}
/* The header holds the title + the mode tabs + the model select + the backend badge.
   At 380px these don't fit on one row (the model select got clipped), so the header WRAPS:
   the title claims the first row, the controls flow onto the next. */
.chat-head { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; padding: 10px 12px; border-bottom: 1px solid var(--line); }
.chat-title { font-size: 13px; font-weight: 700; color: var(--ink); flex: 1 1 100%; }
.chat-model { font-size: 12px; padding: 4px 6px; border: 1px solid var(--line); border-radius: 6px; background: var(--paper); flex: 1 1 auto; min-width: 0; }
.chat-backend { font-size: 10px; font-weight: 700; letter-spacing: .05em; text-transform: uppercase; color: var(--ink-faint); background: var(--paper); border: 1px solid var(--line); border-radius: 5px; padding: 2px 6px; }
.chat-disclaimer { font-size: 10.5px; color: var(--ink-faint); margin: 0; padding: 6px 12px; border-bottom: 1px solid var(--line-soft); }
.chat-log { flex: 1; min-height: 60px; overflow-y: auto; padding: 12px; display: flex; flex-direction: column; gap: 10px; }
.chat-empty { font-size: 12.5px; color: var(--ink-faint); margin: auto; text-align: center; }
.chat-turn { display: flex; flex-direction: column; gap: 3px; max-width: 92%; }
.chat-turn.you { align-self: flex-end; align-items: flex-end; }
.chat-turn.ai { align-self: flex-start; }
.chat-turn-role { font-size: 10px; font-weight: 700; letter-spacing: .05em; text-transform: uppercase; color: var(--ink-faint); }
.chat-turn-text { font-size: 13px; line-height: 1.5; color: var(--ink); white-space: pre-wrap; word-break: break-word; padding: 8px 11px; border-radius: 12px; background: var(--paper); border: 1px solid var(--line-soft); }
.chat-turn.you .chat-turn-text { background: var(--accent-wash); border-color: var(--accent-wash); }
.chat-turn-text.dim { color: var(--ink-faint); font-style: italic; }
/* The floating ChatBubble's rendered-markdown AI reply (inline-styled bubble; this class targets
   the injected HTML so long lines + fenced code blocks WRAP instead of forcing a horizontal
   scroll out of the chat box). */
/* NOTE: the floating research chat bubble now reuses .chat-panel/.chat-log directly (a
   fixed-height flex column, so flex:1 on .chat-log resolves reliably without needing a
   max-height + !important hack) — the old .research-chat-panel/.research-chat-log
   !important overrides they used are retired; ChatBubble no longer references them. */

.chat-ai-md { overflow-wrap: anywhere; word-break: break-word; min-width: 0; }
.chat-ai-md pre {
  white-space: pre-wrap; overflow-wrap: anywhere; word-break: break-word;
  max-width: 100%; overflow-x: auto; margin: 6px 0; padding: 8px 10px;
  background: rgba(15,23,42,0.06); border-radius: 6px; font-size: 0.82rem;
}
.chat-ai-md code { white-space: pre-wrap; overflow-wrap: anywhere; word-break: break-word; }
.chat-ai-md p, .chat-ai-md li, .chat-ai-md h1, .chat-ai-md h2, .chat-ai-md h3 { overflow-wrap: anywhere; }

/* Rendered-markdown assistant replies: normal whitespace + styled block elements. */
.chat-turn-text.md { white-space: normal; }
.chat-turn-text.md > :first-child { margin-top: 0; }
.chat-turn-text.md > :last-child { margin-bottom: 0; }
.chat-turn-text.md p { margin: 6px 0; line-height: 1.5; }
.chat-turn-text.md ul, .chat-turn-text.md ol { margin: 6px 0; padding-left: 20px; }
.chat-turn-text.md li { margin: 2px 0; }
.chat-turn-text.md h1, .chat-turn-text.md h2, .chat-turn-text.md h3 {
  font-size: 13.5px; font-weight: 700; letter-spacing: -.01em; margin: 10px 0 4px;
}
.chat-turn-text.md code {
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11.5px;
  background: var(--accent-wash); padding: 1px 5px; border-radius: 4px;
}
.chat-turn-text.md pre {
  background: var(--paper); border: 1px solid var(--line); border-radius: 6px;
  padding: 8px 10px; overflow-x: auto; margin: 6px 0;
}
.chat-turn-text.md pre code { background: none; padding: 0; }
.chat-turn-text.md table { border-collapse: collapse; margin: 6px 0; font-size: 12px; width: 100%; }
.chat-turn-text.md th, .chat-turn-text.md td {
  border: 1px solid var(--line); padding: 4px 8px; text-align: left; vertical-align: top;
}
.chat-turn-text.md th { background: var(--accent-wash); font-weight: 700; }
.chat-turn-text.md a { color: var(--accent-ink); }
.chat-turn-text.md strong { font-weight: 700; }
.chat-compose { display: flex; gap: 8px; padding: 10px 12px; border-top: 1px solid var(--line); align-items: flex-end; }
.chat-input { flex: 1; resize: none; font: inherit; font-size: 13px; padding: 8px 10px; border: 1px solid var(--line); border-radius: 8px; }
.chat-send { border: none; background: var(--accent); color: #fff; font-size: 13px; font-weight: 600; padding: 8px 14px; border-radius: 8px; cursor: pointer; }
.chat-send:disabled { opacity: .5; cursor: not-allowed; }
/* Wraps the Send button + "New chat" link stacked beside the composer textarea. */
.chat-send-col { display: flex; flex-direction: column; gap: 4px; }
.chat-mode-toggle { display: flex; border: 1px solid var(--line); border-radius: 7px; overflow: hidden; flex-shrink: 0; }
.chat-mode-btn { border: none; background: transparent; color: var(--ink-soft); font-size: 11.5px; font-weight: 700; padding: 4px 10px; cursor: pointer; transition: background .12s var(--ease), color .12s var(--ease); }
.chat-mode-btn:not(:last-child) { border-right: 1px solid var(--line); }
.chat-mode-btn.active { background: var(--accent); color: #fff; }

/* ---- Project-aware chat (#54) -------------------------------------------- */
/*
 * .chat-finding-banner: shows which specific finding the Project chat is focused on.
 * Compact strip between the mode disclaimer and the message log.
 *
 * .ask-finding-btn: the "Ask about this finding" affordance that appears in the
 * audit findings table, triggering the Project chat mode pre-seeded with the finding.
 */
.chat-finding-banner {
  display: flex; align-items: center; gap: 8px; padding: 5px 12px;
  background: var(--accent-wash); border-bottom: 1px solid var(--accent-wash);
  font-size: 11.5px; flex-wrap: wrap;
}
.chat-finding-label { color: var(--ink-faint); font-weight: 600; }
.chat-finding-rule { font-weight: 700; color: var(--accent-ink); font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
.chat-finding-loc { color: var(--ink-soft); font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 10.5px; }
/* "Ask about this finding" button in findings tables */
.ask-finding-btn {
  border: 1px solid var(--line); background: var(--paper); color: var(--accent-ink);
  font-size: 11px; font-weight: 600; padding: 3px 9px; border-radius: 6px;
  cursor: pointer; white-space: nowrap;
  transition: background .12s var(--ease), border-color .12s var(--ease);
}
.ask-finding-btn:hover { background: var(--accent-wash); border-color: var(--accent-ink); }

/* ---- in-app terminal (issue #38) ------------------------------------------ */
/*
 * Layout mirror of .chat-fab / .chat-panel, offset to the LEFT of the chat FAB
 * so both are always reachable. The FAB is a rounded square (matching chat-fab)
 * but uses the ink palette — a "tool" affordance, not a bright CTA.
 *
 * RUNTIME-TODO: xterm.js is injected from jsdelivr CDN. Offline or CSP-strict
 * environments will need xterm.js vendored locally (served from the BFF or
 * bundled as a data-URL). The CSS variables below keep the terminal colors
 * consistent with the app palette.
 */
.term-fab {
  /* Rounded square, ink-toned — reads as a tool affordance next to the terracotta chat FAB. */
  position: fixed; right: 76px; bottom: 22px; z-index: 1000;
  width: 46px; height: 46px; border-radius: var(--r-md);
  border: 1px solid var(--line);
  background: var(--ink); color: var(--paper); font-size: 14px;
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-weight: 700;
  cursor: pointer; letter-spacing: -.02em;
  box-shadow: var(--shadow-card); transition: transform .15s var(--ease), background .15s var(--ease);
}
.term-fab:hover { background: #2e2d2a; transform: translateY(-1px); }

.term-panel {
  position: fixed; right: 76px; bottom: 86px; z-index: 1000;
  width: 640px; max-width: calc(100vw - 96px); height: 420px; max-height: calc(100vh - 130px);
  display: flex; flex-direction: column;
  /* Transparent fill (frosted via backdrop-blur only): the xterm canvas on top carries the single
     translucent layer (rgba theme + allowTransparency in terminal.rs). Tinting here too would
     compound with the canvas to near-opaque, which is the bug this avoids. */
  background: transparent; backdrop-filter: blur(12px); -webkit-backdrop-filter: blur(12px);
  border: 1px solid #2e2d2a; border-radius: var(--r-md);
  box-shadow: var(--shadow-pop); overflow: hidden;
}
/* Hidden state for a closed-but-mounted panel. visibility:hidden (NOT display:none)
   keeps the layout box sized so the xterm canvas stays alive + painted across reopen;
   pointer-events:none lets clicks pass through the invisible box. */
.term-panel.term-hidden { visibility: hidden; pointer-events: none; }

/* Tab bar */
.term-tabs {
  display: flex; align-items: center; gap: 2px;
  padding: 6px 8px 0; background: #111110;
  border-bottom: 1px solid #2e2d2a; flex-shrink: 0; overflow-x: auto;
}
.term-tab {
  display: flex; align-items: center; gap: 6px;
  padding: 5px 12px 5px 10px;
  border: 1px solid transparent; border-bottom: none;
  border-radius: var(--r-sm) var(--r-sm) 0 0;
  background: transparent; color: var(--ink-faint); font-size: 12px;
  cursor: pointer; transition: background .15s var(--ease), color .15s var(--ease);
  white-space: nowrap;
}
.term-tab:hover { background: #2e2d2a; color: var(--paper); }
.term-tab.active { background: #1b1a18; color: var(--paper); border-color: #2e2d2a; }
.term-tab-label { font-size: 12px; }
.term-tab-close {
  font-size: 13px; line-height: 1; color: var(--ink-faint);
  padding: 1px 3px; border-radius: 4px;
  transition: background .12s var(--ease), color .12s var(--ease);
}
.term-tab-close:hover { background: #3a3834; color: #fff; }
.term-tab-add {
  padding: 5px 11px; border: none; background: transparent;
  color: var(--ink-faint); font-size: 16px; cursor: pointer; border-radius: 6px;
  transition: background .12s var(--ease), color .12s var(--ease); line-height: 1;
}
.term-tab-add:hover { background: #2e2d2a; color: var(--paper); }

/* Session body: fills remaining space */
.term-body {
  flex: 1; overflow: hidden; position: relative;
}

/* Each session div fills the body. Only the active one is display:block. */
.term-session {
  width: 100%; height: 100%;
  /* xterm.js positions its canvas absolutely inside this container. */
  position: relative; overflow: hidden;
}

/* Placeholder when no tabs are open */
.term-empty {
  display: flex; align-items: center; justify-content: center;
  width: 100%; height: 100%;
  font-size: 13px; color: #6c6862;
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
}

/* ---- agent-activity drawer ------------------------------------------------ */
.agent-activity { margin: 10px 0; }
.agent-activity-toggle {
  border: 1px solid var(--line); background: var(--surface); color: var(--ink);
  font-size: 12.5px; font-weight: 600; padding: 6px 12px; border-radius: 8px; cursor: pointer;
}
.agent-activity-toggle:hover:not(:disabled) { border-color: var(--accent); color: var(--accent-ink); }
.agent-activity-toggle:disabled { opacity: .5; cursor: default; }
.agent-drawer { margin-top: 10px; border: 1px solid var(--line); border-radius: 10px; background: var(--surface); overflow: hidden; }
.agent-drawer-empty { font-size: 12.5px; color: var(--ink-soft); padding: 14px; margin: 0; }
.agent-tabs { display: flex; gap: 6px; padding: 10px; flex-wrap: wrap; border-bottom: 1px solid var(--line); }
.agent-tab {
  display: flex; flex-direction: column; gap: 2px; text-align: left;
  border: 1px solid var(--line); background: var(--surface); border-radius: 8px; padding: 6px 10px; cursor: pointer;
}
.agent-tab.on { border-color: var(--accent); background: var(--accent-wash); }
.agent-tab.blocked { border-color: #e3b7ac; }
.agent-tab-role { font-size: 12.5px; font-weight: 600; color: var(--ink); }
.agent-tab-status { font-size: 10px; font-weight: 700; letter-spacing: .04em; text-transform: uppercase; }
.agent-tab-status.running { color: var(--accent-ink); }
.agent-tab-status.done { color: var(--good); }
.agent-tab-status.blocked { color: #c0392b; }
.agent-detail { padding: 12px; display: flex; flex-direction: column; gap: 6px; }
.agent-detail-label { font-size: 10.5px; font-weight: 700; letter-spacing: .05em; text-transform: uppercase; color: var(--ink-faint); margin: 6px 0 0; }
.agent-prompt, .agent-output {
  margin: 0; padding: 10px 12px; border: 1px solid var(--line); border-radius: 8px; background: var(--surface);
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; line-height: 1.5;
  white-space: pre-wrap; word-break: break-word; max-height: 240px; overflow-y: auto;
}
.agent-output { background: #1b1a18; color: #ece9e3; border-color: #1b1a18; }
.saved-inspections { display: flex; flex-direction: column; gap: 10px; margin: 0 0 14px; }
.saved-inspection-reasons { margin: 4px 0 8px 18px; padding: 0; font-size: 12px; }
.saved-inspection-list { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 6px; font-size: 12.5px; }
.saved-inspection-other-button { margin-left: 8px; }
.agent-superseded-note { margin: 0; font-size: 11px; font-style: italic; color: var(--ink-faint); }

/* ---- AI clarify suggestions ----------------------------------------------- */
.clarify-suggest-row { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; margin: 6px 0 8px; }
.clarify-suggestions { display: flex; flex-direction: column; gap: 6px; margin-bottom: 10px; }
.clarify-suggestion {
  text-align: left; border: 1px solid var(--line); background: var(--accent-wash); color: var(--ink);
  font-size: 12.5px; line-height: 1.4; padding: 8px 11px; border-radius: 8px; cursor: pointer;
}
.clarify-suggestion:hover { border-color: var(--accent); }

/* ---- fix audited items (governed remediation) ----------------------------- */
.fix-panel { margin: 18px 0; padding: 14px 16px; border: 1px solid var(--line); border-radius: 12px; background: var(--surface); }
.fix-row { display: flex; align-items: center; gap: 14px; padding: 8px 0; border-bottom: 1px solid var(--line-soft); }
.fix-row:last-of-type { border-bottom: none; }
.fix-repo { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 13px; font-weight: 600; color: var(--ink); flex: 1; }
.fix-count { font-size: 12.5px; color: var(--ink-soft); }
.fix-msg { font-size: 12.5px; color: var(--accent-ink); margin: 10px 0 0; line-height: 1.5; }

/* ---- suppression registry (audit view) ------------------------------------ */
.sups-panel { margin: 18px 0; padding: 14px 16px; border: 1px solid var(--line); border-radius: 12px; background: var(--surface); }
.sups-head { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
.sups-list { display: flex; flex-direction: column; gap: 6px; margin-top: 10px; }
.sup-row { display: flex; align-items: center; gap: 10px; padding: 7px 0; border-bottom: 1px solid var(--line-soft); flex-wrap: wrap; font-size: 12.5px; }
.sup-row.stale { opacity: .7; }
.sup-rule { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-weight: 600; color: var(--ink); }
.sup-source { font-size: 10px; font-weight: 700; text-transform: uppercase; letter-spacing: .04em; padding: 2px 6px; border-radius: 5px; background: var(--paper); border: 1px solid var(--line); color: var(--ink-soft); }
.sup-source.inline { color: var(--accent-ink); border-color: var(--accent-wash); }
.sup-loc { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11.5px; color: var(--ink-faint); }
.sup-reason { color: var(--ink-soft); flex: 1; min-width: 120px; }
.sup-ticket { font-size: 11px; font-weight: 600; color: var(--accent-ink); }
.sup-who { font-size: 11px; color: var(--ink-faint); }
.sup-stale-tag { font-size: 10px; font-weight: 700; text-transform: uppercase; color: #c0392b; border: 1px solid #e3b7ac; border-radius: 5px; padding: 2px 6px; }
/* `.ignore-reason` / `.ignore-ticket`: removed with the §9.2 textareas. `.ignore-ticket` had
   already outlived its markup. */
/* Suppressions registry — read-only table with its OWN scroll (so it never stretches the page),
   a sticky header, and a table-row override for .sup-row (which is flex in the legacy list view). */
.sups-scroll { max-height: 320px; overflow-y: auto; margin-top: 10px; border: 1px solid var(--line); border-radius: 8px; }
.sups-table { width: 100%; border-collapse: collapse; font-size: 12px; }
.sups-table thead th { position: sticky; top: 0; background: var(--surface); text-align: left; padding: 6px 9px; font-size: 10.5px; font-weight: 800; text-transform: uppercase; letter-spacing: .03em; color: var(--ink-faint); border-bottom: 1px solid var(--line); }
.sups-table tbody td { padding: 6px 9px; border-top: 1px solid var(--line-soft); vertical-align: top; color: var(--ink-soft); }
.sups-table tr.sup-row { display: table-row; }
.sups-table tr.sup-row.stale { opacity: .65; }
.sup-repo { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11.5px; color: var(--ink-faint); }
.sup-active-tag { font-size: 10px; font-weight: 700; text-transform: uppercase; color: var(--ink-faint); border: 1px solid var(--line); border-radius: 5px; padding: 2px 6px; }

/* ---- projects home (the gate) --------------------------------------------- */
.project-gate { flex: 1; width: 100%; overflow-y: auto; display: flex; justify-content: center; background: var(--paper); }
.pg-inner { width: 100%; max-width: 720px; padding: 56px 28px 80px; }
.pg-empty { font-size: 14px; color: var(--ink-soft); margin: 18px 0; }
.pg-list { display: flex; flex-direction: column; gap: 10px; margin: 12px 0 24px; }
.pg-count { font-size: 13px; color: var(--ink-soft); margin: 24px 0 8px; }
.pg-search { width: 100%; box-sizing: border-box; padding: 9px 12px; font-size: 13px; }
.pg-no-match .pg-empty { margin: 18px 0 10px; overflow-wrap: anywhere; }
/* flex-wrap so the actions row drops below the name/meta column instead of overflowing
   horizontally below ~1000px (page-wide is 90% width, so this triggers well before the
   viewport itself is narrow). */
.pg-card { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 16px; padding: 16px 18px; border: 1px solid var(--line); border-radius: var(--r-md); background: var(--surface); box-shadow: var(--shadow-card); }
.pg-card-main { display: flex; flex-direction: column; gap: 4px; min-width: 0; flex: 1 1 260px; }
/* Long project names ellipsize instead of forcing the card wider / pushing actions off. */
.pg-card-name { font-size: 16px; font-weight: 700; color: var(--ink); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 100%; }
.pg-card-meta { font-size: 12.5px; color: var(--ink-soft); }
.pg-card-actions { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; }
/* One consistent button style/size across the card actions (Export / Delete / Open). */
.pg-card-actions button { font-size: 13px; font-weight: 600; padding: 8px 16px; border-radius: 8px; cursor: pointer; border: 1px solid transparent; transition: all .15s var(--ease); }
.pg-btn-secondary { border-color: var(--line); background: var(--surface); color: var(--ink); }
.pg-btn-secondary:hover { border-color: var(--accent); color: var(--accent-ink); }
.pg-btn-danger { border-color: var(--line); background: var(--surface); color: var(--ink-soft); }
.pg-btn-danger:hover { border-color: #c0392b; color: #c0392b; }
.pg-btn-danger.confirm { background: #c0392b; border-color: #c0392b; color: #fff; }
/* These two buttons relabel on the first click ("Delete" -> "Confirm delete", "Reset
   onboarding" -> "Confirm reset"); a min-width keeps the row from jumping width when the
   label changes. */
.pg-btn-secondary, .pg-btn-danger { min-width: 108px; text-align: center; }
.onboard-browse { margin: 8px 0 0; }
.onboard-address { margin: 10px 0 0; }
.onboard-address-row { display: flex; gap: 8px; align-items: center; }
.onboard-address-input { flex: 1; min-width: 0; padding: 6px 8px; font: inherit; }
.onboard-address-progress, .onboard-address-folder { margin: 6px 0 0; font-size: 13px; }
.onboard-address-offer { margin: 6px 0 0; display: flex; flex-direction: column; gap: 6px; align-items: flex-start; }

/* ── Greenfield scaffold form ──────────────────────────────────────────────── */
.gf-form { display: flex; flex-direction: column; gap: 18px; margin-bottom: 20px; }
.gf-field { display: flex; flex-direction: column; gap: 5px; }
.gf-label { font-size: 12px; font-weight: 600; color: var(--ink); }
.gf-hint { font-size: 12px; color: var(--ink-soft); line-height: 1.5; margin: 0; }
.gf-input { width: 100%; box-sizing: border-box; padding: 8px 10px; border: 1px solid var(--line); border-radius: 8px; font-size: 13px; font-family: inherit; color: var(--ink); background: var(--paper); }
.gf-input:focus { outline: none; border-color: var(--accent); box-shadow: 0 0 0 2px var(--accent-wash); }
.gf-dir-row { display: flex; align-items: center; gap: 8px; }
.gf-dir-path { flex: 1; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; color: var(--ink); background: var(--surface); border: 1px solid var(--line); border-radius: 7px; padding: 6px 10px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.gf-dir-empty { color: var(--ink-faint); font-style: italic; }
.gf-rules-list { display: flex; flex-direction: column; gap: 4px; max-height: 320px; overflow-y: auto; padding: 8px; border: 1px solid var(--line); border-radius: 8px; background: var(--paper); }
.gf-rules-group-h { font-size: 11px; font-weight: 700; color: var(--ink-soft); text-transform: uppercase; letter-spacing: 0.04em; margin: 8px 0 3px; }
.gf-rules-group-h:first-child { margin-top: 0; }
.gf-rule-row { display: flex; align-items: baseline; gap: 6px; padding: 4px 2px; cursor: pointer; font-size: 12.5px; border-radius: 5px; transition: background .1s var(--ease); }
.gf-rule-row:hover { background: var(--surface); }
.gf-rule-id { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; color: var(--accent); font-size: 12px; white-space: nowrap; }
.gf-rule-title { color: var(--ink); }
.gf-rule-domain { color: var(--ink-faint); font-size: 11px; }
/* Greenfield result panel */
.gf-result { margin-top: 16px; padding: 14px 16px; border-radius: 10px; }
.gf-result-ok { background: #f0faf3; border: 1px solid #a3d9b1; }
.gf-result-err { background: #fff5f5; border: 1px solid #f5c0c0; }
.gf-result-h { font-weight: 700; font-size: 14px; color: var(--ink); margin: 0 0 5px; }
.gf-result-msg { font-size: 13px; color: var(--ink-soft); margin: 0 0 10px; line-height: 1.5; }
.gf-result-files { margin: 8px 0; }
.gf-result-files-h { font-size: 12px; font-weight: 600; color: var(--ink-soft); margin: 0 0 4px; }
.gf-result-files ul { margin: 0; padding-left: 16px; }
.gf-result-file { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; color: var(--ink); }
.gf-result-sha { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; color: var(--ink-soft); margin: 6px 0 0; }
.gf-result-path { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; color: var(--ink-soft); margin: 4px 0 0; }
.gf-result-next { font-size: 12px; color: var(--ink-soft); margin: 10px 0 0; line-height: 1.5; }
.scan-domains-note { font-size: 12.5px; line-height: 1.55; color: var(--ink-soft); background: var(--paper); border: 1px solid var(--line); border-left: 3px solid var(--accent); border-radius: 8px; padding: 10px 14px; margin: 0 0 12px; }
.scan-domains-note b { color: var(--ink); }
.audit-cta { margin: 20px 0; padding: 16px; border: 1px solid var(--line); border-radius: 12px; background: var(--accent-wash); }

/* ---- rule detail modal (click a row) -------------------------------------- */
/* Proposed-rules table: per-domain "select all" as a column-filter-style
   multi-select. Trigger opens a FIXED-HEIGHT, scrollable checkbox list. */
.onboard-final-step {
  margin-top: 16px; padding: 14px; border: 1px solid var(--accent);
  border-radius: 11px; background: var(--accent-wash);
}
/* Onboarding status + lifecycle action bar (auto-saved indicator, start-over, finish). */
.onboard-actionbar {
  display: flex; align-items: center; gap: 10px; flex-wrap: wrap;
  margin: 12px 0 4px;
}
.onboard-actionbar-spacer { flex: 1 1 auto; }
.form-not-saved { font-size: 12px; font-weight: 600; color: #f87171; margin-left: 10px; }
.onboard-anew-hint { font-size: 11.5px; color: var(--ink-soft); }
/* Drop btn-run's standalone bottom margin so "Complete onboarding" lines up with "Set up a new inspection". */
.onboard-actionbar .btn-run { margin-bottom: 0; }
.onboard-saved {
  font-size: 12px; font-weight: 600; color: #2f8f5b;
}
.onboard-save-error {
  font-size: 12px; font-weight: 600; color: #f87171;
}
.onboard-option-conflicts {
  margin: 4px 0 12px; padding: 10px 12px; border: 1px solid #b42318; border-radius: 9px;
  font-size: 12.5px;
}
.onboard-option-conflict { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; margin-top: 6px; }
.onboard-step-eyebrow {
  display: inline-block; font-size: 10.5px; font-weight: 800; letter-spacing: .06em;
  text-transform: uppercase; color: var(--accent); margin-bottom: 8px;
}

.job-progress-scope { display: flex; align-items: center; gap: 7px; flex-wrap: wrap; margin-top: 8px; }
.job-progress-scope-h { font-size: 11.5px; font-weight: 700; color: var(--ink-soft); }
.job-progress-repo {
  font-size: 11px; font-weight: 600; font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  color: var(--ink); background: var(--surface); border: 1px solid var(--line);
  border-radius: 999px; padding: 2px 9px;
}
.job-progress-scope-note { font-size: 11px; color: var(--ink-faint); flex-basis: 100%; }

.repo-health { margin: 4px 0 16px; padding: 12px 14px; border: 1px solid var(--line); border-radius: 10px; background: var(--surface); }
.repo-health-ok { font-size: 12.5px; color: #166534; margin: 0; font-weight: 600; }
.repo-health-warn { margin-bottom: 8px; }
.repo-health-warn-h { font-size: 13px; font-weight: 800; color: #92400e; }
.repo-health-row { display: flex; align-items: center; gap: 9px; padding: 5px 0; flex-wrap: wrap; }
.repo-health-icon { font-weight: 800; font-size: 12px; width: 16px; text-align: center; }
.repo-health-icon.ok { color: #166534; }
.repo-health-icon.bad { color: #b45309; }
.repo-health-repo { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12.5px; font-weight: 600; color: var(--ink); }
.repo-health-path { font-size: 11.5px; color: var(--ink-faint); font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
.repo-health-reason { font-size: 12px; color: var(--ink-soft); flex: 1; min-width: 200px; }

.pg-onboard-badge {
  display: inline-block; font-size: 10px; font-weight: 800; letter-spacing: .03em;
  text-transform: uppercase; border-radius: 999px; padding: 1px 8px; margin-left: 8px;
  color: var(--ink-soft); background: var(--surface); border: 1px solid var(--line);
}
.pg-onboard-badge.done { color: #4ade80; background: rgba(22,163,74,0.18); border-color: rgba(22,163,74,0.35); }

/* `.nr-flag` and `.nr-reason` went out with the "Needs review" column's cell renderer
   (design §9.3) — the chip is now chorale's own badge and the 300px inline reason is gone.
   `.nr-inline` stays: it bolds the `[needs review: …]` marker inside the detail pane's and
   the finding modal's explanation body, which is exactly where §9.3 relocates the text. */
.nr-inline { color: #92400e; }

.arm-note { font-size: 11.5px; color: var(--ink-soft); line-height: 1.5; margin: 8px 0 0; max-width: 90ch; }
.arm-note code { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11px; background: var(--accent-wash); padding: 1px 5px; border-radius: 5px; }

/* Apply overwrite-confirm modal: per-repo list of governance files that will be clobbered. */
.apply-overwrite-list { display: flex; flex-direction: column; gap: 10px; margin: 4px 0 8px; max-height: 320px; overflow-y: auto; }
.apply-overwrite-repo { border: 1px solid var(--line); border-radius: 8px; padding: 10px 12px; background: var(--surface-2, rgba(0,0,0,0.02)); }
.apply-overwrite-repo-name { display: block; font-weight: 600; font-size: 12.5px; margin-bottom: 6px; }
.apply-overwrite-files { list-style: disc; margin: 0; padding-left: 18px; display: flex; flex-direction: column; gap: 3px; }
.apply-overwrite-files li { font-size: 12px; color: var(--ink-soft); }
.apply-overwrite-files code { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11px; background: var(--accent-wash); padding: 1px 5px; border-radius: 5px; }

/* ── Pass 2: the five-kind taxonomy on the curator workbench ──────────────────────────────
   The kind switcher is the PRIMARY axis (one tab per kind surface); the triage switch below
   it is secondary and belongs to the Queue alone. */
.kind-switch { display: flex; gap: 6px; margin: 4px 0 10px; flex-wrap: wrap; }
.kind-tab {
  display: inline-flex; align-items: center; gap: 7px;
  border: 1px solid var(--line); background: var(--surface); color: var(--ink-soft);
  font-size: 13px; font-weight: 700; padding: 8px 15px; border-radius: 8px; cursor: pointer;
  transition: border-color .15s var(--ease), color .15s var(--ease), background .15s var(--ease);
}
.kind-tab:hover { border-color: var(--accent); color: var(--ink); }
.kind-tab.active { background: var(--accent); border-color: var(--accent); color: #fff; }
.kind-tab.active .triage-tab-count { background: rgba(255,255,255,.25); color: #fff; }
/* The alarm chip: rows with no kind at all. Red and loud, because it means an unmapped
   emission path upstream — a pipeline bug, not a finding class. */
.kind-unspecified-chip {
  font-size: 10.5px; font-weight: 800; letter-spacing: .02em; white-space: nowrap;
  padding: 1px 7px; border-radius: 999px;
  color: #fff; background: #d4332b; border: 1px solid #d4332b;
}

/* Kind chip in the findings row. Defect = red family, Deviation = blue family; unspecified is
   a red OUTLINE so it never reads as "just another kind". */
.kind-chip {
  display: inline-block; font-size: 10px; font-weight: 800; letter-spacing: .03em;
  text-transform: uppercase; border-radius: 999px; padding: 1px 8px; white-space: nowrap;
}
.kind-chip.kind-defect { color: #7f1d1d; background: #fecaca; border: 1px solid #fecaca; }
.kind-chip.kind-deviation { color: #1e3a8a; background: #bfdbfe; border: 1px solid #bfdbfe; }
.kind-chip.kind-unspecified { color: #d4332b; background: transparent; border: 1px dashed #d4332b; }
/* The three informational kinds share ONE neutral treatment. They are not a severity ladder
   and not an accusation; giving each its own colour would imply a ranking between "you follow
   this convention", "you are split" and "we could not look". */
.kind-chip.kind-informational { color: #334155; background: #e2e8f0; border: 1px solid #e2e8f0; }

/* ── THE RULE HUB (design §8) ────────────────────────────────────────────────
   One join, reached from every surface that shows a rule id. `.rule-hub-link` is that door:
   a button that reads as the rule id it names, so the affordance is the identifier itself
   rather than a separate icon the eye has to find 400 times in a sitting. */
.rule-hub-link {
  appearance: none; background: none; border: none; padding: 0; margin: 0;
  font: inherit; color: var(--accent); cursor: pointer;
  text-decoration: underline; text-decoration-style: dotted; text-underline-offset: 3px;
}
.rule-hub-link:hover { text-decoration-style: solid; }
.rule-hub { display: flex; flex-direction: column; gap: 8px; }
.rule-hub-eyebrow {
  margin: 0; font-size: 10.5px; font-weight: 800; letter-spacing: .06em;
  text-transform: uppercase; color: var(--ink-soft);
}
.rule-hub-head { display: flex; align-items: center; gap: 9px; flex-wrap: wrap; }
.rule-hub-id { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 13px; font-weight: 800; }
.rule-hub-outcome { margin: 0; font-size: 13.5px; line-height: 1.5; color: var(--ink); }
.rule-hub-meta { display: flex; gap: 6px; flex-wrap: wrap; }
/* The conforming count, and the sentence that says there is nothing behind it. Styled as a
   note rather than as a link-looking row precisely because it is NOT clickable: the
   conforming sites are not in the scan data, only their count. */
.rule-hub-conforming {
  margin: 0; font-size: 12px; color: var(--ink-soft); line-height: 1.5;
  border-left: 2px solid var(--line); padding-left: 9px;
}
.rule-hub-conflict {
  margin: 0; font-size: 12px; line-height: 1.5; color: #7f1d1d;
  background: #fef2f2; border: 1px solid #fecaca; border-radius: 7px; padding: 8px 10px;
}
/* The ALTERNATIVES CONTEXT inside the hub (design §9.1): which option the rule was judged
   against, who chose it, and why. Read-only — it adds no control, which is what keeps §8's
   "exactly one navigation" invariant true of the hub. */
.rule-hub-alt {
  display: flex; flex-direction: column; gap: 6px;
  border-top: 1px solid var(--line); padding-top: 9px;
}
.rule-hub-alt-line {
  margin: 0; font-size: 12.5px; color: var(--ink); line-height: 1.6;
  display: flex; align-items: center; gap: 7px; flex-wrap: wrap;
}
.rule-hub-alt-why { margin: 0; font-size: 12px; color: var(--ink-soft); line-height: 1.55; max-width: 80ch; }
.rule-hub-alt-where { margin: 0; font-size: 11.5px; color: var(--ink-faint); line-height: 1.5; }
.rule-hub-actions { display: flex; gap: 8px; flex-wrap: wrap; margin-top: 2px; }
.rule-hub-modal { max-width: 620px; }

/* The three informational panels. Deliberately plain lists at this stage: their real
   per-rule decisions (adopt, recommend) land in a later step, and a button with nothing
   behind it is a dead affordance. NO severity is rendered on any of them — these kinds ship
   at `info` by construction, so a severity badge would imply a ranking that does not exist. */
.kind-panel { margin: 4px 0 14px; }
.kind-panel-sub { font-size: 12.5px; color: var(--ink-soft); line-height: 1.55; margin: 0 0 10px; max-width: 95ch; }
.kind-panel-empty { font-size: 12.5px; color: var(--ink-soft); margin: 10px 0 14px; }
.kind-panel-list { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 1px; }
.kind-panel-row {
  display: flex; align-items: baseline; gap: 12px; flex-wrap: wrap;
  padding: 7px 11px; background: var(--surface); border: 1px solid var(--line); border-radius: 7px;
}
.kind-panel-rule { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11.5px; font-weight: 700; }
.kind-panel-label { font-size: 12.5px; color: var(--ink); flex: 1 1 320px; }
.kind-panel-repo { font-size: 11px; color: var(--ink-soft); }
.kind-panel-group { margin: 0 0 12px; }
.kind-panel-group-h {
  font-size: 11px; font-weight: 800; letter-spacing: .04em; text-transform: uppercase;
  color: var(--ink-soft); margin: 0 0 5px;
}

/* THE GATED CONVENTION COMMIT (design §3; the owner's Q3 + Q4 rulings). Adoption is opt-out,
   so the two things that must be legible at a glance are (a) which rows are selected and
   (b) which selected rows the curator has never opened. The "not opened" flag is therefore
   loud, and it is the same flag in the panel and in the dialog's list. */
.adopt-exceptions-note { color: var(--ink-faint); }
.adopt-group { margin-bottom: 18px; }
.adopt-row { align-items: center; }
.adopt-row.skipped { opacity: .62; }
.adopt-state {
  font-size: 10.5px; font-weight: 800; letter-spacing: .05em; text-transform: uppercase;
  border-radius: 5px; padding: 2px 7px; white-space: nowrap;
}
.adopt-state.on { color: #14532d; background: #bbf7d0; }
.adopt-state.off { color: var(--ink-soft); background: var(--paper); border: 1px solid var(--line); }
.adopt-status { font-size: 11.5px; color: var(--ink-soft); white-space: nowrap; }
.adopt-unopened-flag {
  font-size: 10.5px; font-weight: 800; letter-spacing: .04em; text-transform: uppercase;
  color: #92400e; background: #fde68a; border-radius: 5px; padding: 2px 7px; white-space: nowrap;
}
.adopt-open, .adopt-toggle { font-size: 11.5px; padding: 3px 9px; }
.adopt-jump { font-size: 11.5px; padding: 3px 9px; margin-top: 2px; }
.adopt-pick { font-size: 12px; padding: 3px 6px; max-width: 280px; }
.adopt-detail {
  flex: 1 1 100%; margin-top: 6px; padding: 8px 10px;
  background: var(--paper); border-radius: 7px; border: 1px solid var(--line);
}
.adopt-detail-line { margin: 0 0 5px; font-size: 12px; color: var(--ink-soft); line-height: 1.55; }
.adopt-detail-line:last-child { margin-bottom: 0; }
.adopt-detail-blocked { margin: 0 0 5px; font-size: 12px; color: #92400e; line-height: 1.55; }
.adopt-filter-bar {
  display: flex; align-items: center; gap: 10px; flex-wrap: wrap;
  margin: 0 0 10px; padding: 7px 11px; border-radius: 7px;
  background: rgba(253,230,138,.28); border: 1px solid #fde68a;
}
.adopt-filter-label { font-size: 12px; color: var(--ink); }
.adopt-filter-clear { font-size: 11.5px; padding: 3px 9px; }
.adopt-commit-bar {
  display: flex; align-items: center; gap: 12px; flex-wrap: wrap;
  margin-top: 8px; padding: 9px 11px; border-radius: 7px;
  background: var(--paper); border: 1px solid var(--line);
}
.adopt-commit-counts { font-size: 12px; color: var(--ink-soft); flex: 1 1 auto; }
.adopt-commit-unopened {
  font-size: 11px; font-weight: 700; color: #92400e; background: #fde68a;
  border-radius: 5px; padding: 2px 8px;
}
.adopt-commit-btn { font-size: 12.5px; }

/* The dialog. Narrower than the rule modal and deliberately dense: every line in it is a
   fact the curator has to read before typing the destination. */
.adopt-dialog { max-width: 560px; }
.adopt-dialog-headline { margin: 12px 0 10px; font-size: 14px; font-weight: 700; color: var(--ink); line-height: 1.5; }
.adopt-dialog-dest { margin: 0 0 6px; font-size: 12.5px; color: var(--ink-soft); }
.adopt-dialog-dest-name {
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-weight: 700;
  color: var(--accent-ink);
}
.adopt-dialog-counts { margin: 0 0 10px; font-size: 12px; color: var(--ink-soft); }
.adopt-dialog-warning {
  margin: 0 0 12px; padding: 9px 11px; border-radius: 7px; line-height: 1.55;
  font-size: 12.5px; font-weight: 600; color: #92400e;
  background: #fde68a; border: 1px solid #f59e0b;
}
.adopt-dialog-list {
  list-style: none; margin: 0 0 14px; padding: 0; max-height: 180px; overflow-y: auto;
  display: flex; flex-direction: column; gap: 1px;
}
.adopt-dialog-item { display: flex; align-items: center; gap: 9px; flex-wrap: wrap; font-size: 11.5px; padding: 3px 0; }
.adopt-dialog-item-rule { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-weight: 700; }
.adopt-dialog-item-label { color: var(--ink-soft); flex: 1 1 auto; }
.adopt-dialog-confirm-label { display: block; margin: 0 0 6px; font-size: 12.5px; color: var(--ink); }
.adopt-dialog-confirm-input {
  width: 100%; box-sizing: border-box; padding: 8px 10px; border-radius: 7px;
  border: 1px solid var(--line); background: var(--surface); color: var(--ink);
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 13px;
}
.adopt-dialog-hint { margin: 7px 0 0; font-size: 12px; color: var(--ink-soft); line-height: 1.5; }
.adopt-dialog-exits { display: flex; justify-content: flex-end; gap: 9px; flex-wrap: wrap; margin-top: 16px; }
.adopt-dialog-commit.shut { opacity: .5; }

/* A rule on more than one tab: a note about the numbers, not an alarm (nothing to do here). */
.kind-conflict-banner {
  margin: 10px 0 14px; padding: 11px 14px; border-radius: 9px;
  background: var(--surface); border: 1px solid var(--line);
}
.kind-conflict-h { margin: 0 0 5px; font-size: 13px; font-weight: 800; color: var(--ink); }
.kind-conflict-b { margin: 0 0 7px; font-size: 12.5px; color: var(--ink-soft); line-height: 1.55; max-width: 95ch; }
.kind-conflict-list { margin: 0; padding-left: 18px; display: flex; flex-direction: column; gap: 2px; }
.kind-conflict-actions { margin-top: 8px; display: flex; align-items: center; gap: 8px; }
.kind-conflict-list li { font-size: 12px; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }

.triage-switch { display: flex; gap: 6px; margin: 4px 0 12px; flex-wrap: wrap; }
.triage-tab {
  display: inline-flex; align-items: center; gap: 7px;
  border: 1px solid var(--line); background: var(--surface); color: var(--ink-soft);
  font-size: 12.5px; font-weight: 600; padding: 7px 13px; border-radius: 8px; cursor: pointer;
  transition: border-color .15s var(--ease), color .15s var(--ease), background .15s var(--ease);
}
.triage-tab:hover { border-color: var(--accent); color: var(--ink); }
.triage-tab.active { background: var(--accent); border-color: var(--accent); color: #fff; }
.triage-tab-count {
  font-size: 11px; font-weight: 800; min-width: 18px; text-align: center;
  padding: 1px 6px; border-radius: 999px; background: var(--accent-wash); color: var(--ink);
}
.triage-tab.active .triage-tab-count { background: rgba(255,255,255,.25); color: #fff; }
.triage-repo-counts { display: flex; gap: 6px 14px; margin: -4px 0 12px; flex-wrap: wrap; font-size: 12px; color: var(--ink-soft); }
.triage-repo-count { font-variant-numeric: tabular-nums; }
.audit-cost-repos { margin: 6px 0 0; padding-left: 18px; font-size: 12px; color: var(--ink-soft); }
.triage-process {
  display: flex; align-items: center; gap: 12px; flex-wrap: wrap;
  margin: 12px 0; padding: 11px 13px;
  background: var(--accent-wash); border: 1px solid var(--line); border-radius: 9px;
}
.td-bucket {
  display: inline-block; font-size: 11px; font-weight: 700; padding: 2px 9px; border-radius: 999px;
}
.td-bucket.later { background: var(--accent-wash); color: var(--ink-soft); border: 1px solid var(--line); }
.td-bucket.now { background: #fde68a; color: #92400e; }

.repo-select {
  display: flex; align-items: center; gap: 10px; flex-wrap: wrap;
  margin: 4px 0 12px; padding: 9px 12px;
  background: var(--accent-wash); border: 1px solid var(--line); border-radius: 9px;
}
.repo-select-label { font-size: 12px; font-weight: 700; color: var(--ink); }
.repo-select-input {
  border: 1px solid var(--line); background: var(--surface); color: var(--ink);
  font-size: 12.5px; font-weight: 600; padding: 6px 10px; border-radius: 8px; cursor: pointer;
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  transition: border-color .15s var(--ease);
}
.repo-select-input:hover { border-color: var(--accent); }
.repo-select-hint { font-size: 11.5px; color: var(--ink-soft); flex: 1; min-width: 220px; }


/* "It's working" spinner — paired with Auditing… / running status text. */
@keyframes camerata-spin { to { transform: rotate(360deg); } }
.spinner {
  display: inline-block; width: 13px; height: 13px; vertical-align: -2px;
  margin-right: 7px; border-radius: 50%;
  border: 2px solid var(--accent-wash); border-top-color: var(--accent);
  animation: camerata-spin .7s linear infinite;
}
.spinner-sm { width: 10px; height: 10px; margin-right: 5px; border-width: 1.5px; }

/* BombeSpinner — a 4x2 bank of rotor drums (homage to the Bletchley Park Bombe).
   Each drum's rotor mark rotates; row speed + column phase are set inline. */
.bombe { display: inline-flex; flex-direction: column; gap: 3px; vertical-align: middle; }
.bombe-row { display: flex; gap: 3px; }
.bombe-drum {
  position: relative; width: 13px; height: 13px; border-radius: 50%;
  border: 1.5px solid var(--ink-faint);
  background: radial-gradient(circle at 50% 40%, var(--surface), var(--accent-wash));
  box-shadow: inset 0 0 2px rgba(0,0,0,.15);
}
.bombe-mark {
  position: absolute; top: 1px; left: 50%; width: 2px; height: 4.5px; margin-left: -1px;
  border-radius: 1px; background: var(--accent);
  transform-origin: 50% 5.5px;            /* pivot on the drum center */
  animation-name: camerata-spin;
  /* CLOCK-LIKE, not a smooth spin: 12 discrete clicks per revolution (the mark jumps
     30deg each tick). All drums in a row share duration + zero delay, so they tick in
     lockstep. `steps()` is what makes the motion choppy. */
  animation-timing-function: steps(12, end);
  animation-iteration-count: infinite;
}
/* Bombe + label rows used where the AI is thinking. */
.audit-thinking, .agent-thinking { display: flex; align-items: center; gap: 11px; margin: 10px 0; }
.audit-thinking-label, .agent-thinking-label {
  font-size: 12.5px; font-weight: 600; color: var(--ink-soft);
  letter-spacing: .02em; font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
}
/* Audit model picker (user owns speed/thoroughness). A 2-col grid (label | value) so the
   7 audit-option rows (model pickers, toggles, scan-mode select, etc.) align their controls
   into one consistent left column instead of each row's flex-wrap settling differently
   depending on label length. */
.audit-model-row {
  display: grid;
  grid-template-columns: 170px 1fr;
  align-items: start;
  column-gap: 10px;
  row-gap: 4px;
  margin: 10px 0;
}
.audit-model-row > .audit-model-label { padding-top: 5px; }
.audit-model-row > *:not(.audit-model-label) { grid-column: 2; }
.audit-model-label { font-size: 12.5px; font-weight: 700; color: var(--ink); }
.audit-model-select {
  border: 1px solid var(--line); background: var(--surface); color: var(--ink);
  font-size: 12.5px; font-weight: 600; padding: 5px 9px; border-radius: 8px; cursor: pointer;
}
.audit-model-select:hover:not(:disabled) { border-color: var(--accent); }
.audit-model-select:disabled { opacity: .55; cursor: default; }
.audit-model-hint { font-size: 11.5px; color: var(--ink-soft); }
/* The Inspection screen's "This run" block: a control and its "?" button side by side. */
.audit-run { margin: 6px 0 4px; }
.audit-run-h { margin: 8px 0 2px; font-size: 13px; color: var(--ink); }
.audit-run-control { display: flex; align-items: center; flex-wrap: wrap; gap: 6px; }
.audit-cost-range { margin: 2px 0 0; font-size: 12px; color: var(--ink-soft); }
.audit-cost-unavailable { font-size: 12.5px; font-weight: 600; color: var(--ink-soft); }
/* The shared help dialog: a small "?" button beside a heading or control, and the fixed overlay it
   opens. The text is selectable and the body scrolls when it is long. */
.help-button {
  display: inline-flex; align-items: center; justify-content: center;
  width: 20px; height: 20px; margin-left: 6px; padding: 0; vertical-align: middle;
  border: 1px solid var(--line); border-radius: 50%; background: var(--surface);
  color: var(--ink-soft); font-size: 12px; font-weight: 700; line-height: 1; cursor: pointer;
}
.export-heading { display: flex; align-items: center; }
.export-heading > p { margin: 0; }
.help-button:hover, .help-button:focus-visible { border-color: var(--accent); color: var(--accent-ink); }
.help-backdrop {
  position: fixed; inset: 0; z-index: 1000; display: flex; align-items: center;
  justify-content: center; background: rgba(0,0,0,.55);
}
.help-dialog {
  display: flex; flex-direction: column; width: min(560px, calc(100vw - 32px));
  max-height: min(70vh, 640px); padding: 16px 18px; border: 1px solid var(--line);
  border-radius: var(--r-lg); background: var(--paper); color: var(--ink);
  box-shadow: var(--shadow-pop); user-select: text; -webkit-user-select: text;
}
.help-dialog:focus { outline: none; }
.help-title { margin: 0 0 8px; font-size: 15px; font-weight: 700; }
.help-body { flex: 1 1 auto; overflow-y: auto; font-size: 13px; line-height: 1.5; color: var(--ink-soft); }
.help-body p { margin: 0 0 10px; }
.help-actions { display: flex; justify-content: flex-end; margin-top: 10px; }
/* Thorough-calibration checkbox (#51). */
.audit-thorough-toggle { display: inline-flex; align-items: center; gap: 7px; font-size: 13px; color: var(--ink); cursor: pointer; }
.audit-thorough-toggle input { width: 15px; height: 15px; cursor: pointer; accent-color: var(--accent); }
.audit-mode-rec { font-size: 11.5px; font-weight: 700; color: var(--accent-ink); white-space: nowrap; }

/* Review settings lane (review spec section 9): the audit model panel's rows above, plus a
   compact number field, the live budget, a red hint and a banner. */
.review-settings-page { max-width: 820px; margin: 24px auto; }
.review-settings .scan-section-h { margin-top: 22px; }
.review-settings-inline { display: flex; align-items: center; flex-wrap: wrap; gap: 8px 12px; }
.review-settings-num { width: 84px; box-sizing: border-box; font-size: 12.5px; font-weight: 600; padding: 5px 9px; }
/* The global form theme sets the border sides one by one; this out-ranks it for a bad value. */
.review-settings input.review-settings-num.review-settings-num[aria-invalid="true"] {
  border-color: var(--danger-color);
}
.review-settings-num:disabled { opacity: .55; cursor: default; }
.review-settings-budget { font-size: 12.5px; font-weight: 700; color: var(--ink); }
.review-settings-bad { font-size: 11.5px; font-weight: 600; color: var(--danger-color); }
.review-settings-effect { font-size: 11.5px; color: var(--ink-soft); }
.review-settings-note { margin: 4px 0 0; max-width: 64ch; line-height: 1.5; }
.review-settings-apply { margin-bottom: 0; }
/* The global theme's amber bevel, drop shadow and text shadow outlive .btn-run:disabled's colours
   and make an inert Apply read as a live secondary button. The doubled class out-ranks the theme. */
.review-settings-apply.review-settings-apply:disabled {
  border-color: var(--line);
  box-shadow: none;
  text-shadow: none;
}
.review-settings-apply:disabled::after { display: none; }
.review-settings-banner {
  margin: 0 0 12px; padding: 9px 12px; font-size: 12.5px; font-weight: 600; color: var(--ink);
  background: rgba(220,38,38,0.12); border: 1px solid var(--danger-color); border-radius: 8px;
}
.review-settings-locked {
  margin: 0 0 12px; padding: 9px 12px; font-size: 12.5px; color: var(--ink);
  background: var(--accent-wash); border: 1px solid var(--accent); border-radius: 8px;
}

/* Product-export options (AuditReportExportPanel: client name / project title / prepared by /
   executive-summary override). Each field is a `.audit-model-row` (the same label|value grid
   the audit-config rows above it use) so the bottom of the panel aligns with the rest of the
   form instead of drifting to its own look. These used to be bare `.addressee-input`s with no
   layout wrapper — that class is a small chip-style input meant to sit inside ITS OWN flex row
   (see `.pg-create-row .addressee-input` etc.), so naked here it rendered inconsistently
   sized/positioned. */
.audit-export-fields { margin: 10px 0; }
.audit-export-input {
  width: 100%; box-sizing: border-box;
  border: 1px solid var(--line); background: var(--surface); color: var(--ink);
  font: inherit; font-size: 13px; padding: 8px 11px; border-radius: 8px;
}
.audit-export-input:disabled { opacity: .55; cursor: not-allowed; }
.audit-export-input:focus { outline: none; border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-wash); }
/* The executive-summary override is a multi-sentence narrative that REPLACES a whole report
   section, not a short label — it needs real room, not the 2-row box it used to get. Sized
   like `.clarify-q`'s textarea treatment, just taller. */
.audit-export-summary {
  width: 100%; box-sizing: border-box; min-height: 170px;
  border: 1px solid var(--line); border-radius: 9px; padding: 10px 12px;
  font: inherit; font-size: 13.5px; color: var(--ink); line-height: 1.5; resize: vertical; background: var(--surface);
}
.audit-export-summary:focus { outline: none; border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-wash); }

/* Async-job live progress bar (Mode 3). */
.job-progress { display: flex; align-items: center; gap: 11px; margin: 10px 0; }
.job-progress-track {
  flex: 1; height: 8px; max-width: 360px; border-radius: 999px;
  background: var(--accent-wash); overflow: hidden;
}
.job-progress-fill {
  height: 100%; background: var(--accent); border-radius: 999px;
  transition: width .4s var(--ease);
}
.job-progress-label {
  font-size: 12px; font-weight: 600; color: var(--ink-soft);
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace; white-space: nowrap;
}

/* Cost panel on the scan screen: spent against approved, and the pause's approval. */
.cost-panel .cost-bar { max-width: none; margin: 8px 0; }
.cost-panel-line { font-size: 12.5px; color: var(--ink-soft); margin: 2px 0; }
.cost-panel-pause { margin-top: 8px; }
.cost-panel-actions { display: flex; gap: 8px; flex-wrap: wrap; margin-top: 8px; }

/* Scan-type selector (Part C): the two "what to scan" checkboxes. */
.scan-type-selector { display: flex; gap: 18px; flex-wrap: wrap; align-items: center; }

/* Deterministic-scan progress — rendered ABOVE the AI agent-activity drawer. Styled to
   sit consistently with the async-job progress bar above. */
.det-progress {
  margin: 12px 0; padding: 12px 14px; border: 1px solid var(--line);
  border-radius: 10px; background: var(--surface);
}
.det-progress-head { display: flex; align-items: baseline; justify-content: space-between; gap: 10px; }
.det-progress-title { font-size: 12.5px; font-weight: 800; color: var(--ink); }
.det-progress-count {
  font-size: 11.5px; font-weight: 600; color: var(--ink-soft);
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace; white-space: nowrap;
}
.det-progress-track {
  height: 8px; border-radius: 999px; background: var(--accent-wash);
  overflow: hidden; margin: 8px 0 10px;
}
.det-progress-fill {
  height: 100%; background: var(--accent); border-radius: 999px;
  transition: width .4s var(--ease);
}
.det-progress-tools { display: flex; flex-direction: column; gap: 5px; }
.det-tool { display: flex; align-items: center; gap: 8px; font-size: 12px; }
.det-tool-glyph { width: 14px; text-align: center; font-weight: 700; }
.det-tool-name { font-weight: 600; color: var(--ink); min-width: 110px; }
.det-tool-findings, .det-tool-state {
  font-size: 11px; color: var(--ink-soft);
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
}
.det-tool-done .det-tool-glyph { color: #2f8f5b; }
.det-tool-running .det-tool-glyph { color: var(--accent); }
.det-tool-starting { opacity: .65; }
.det-tool-not-checked .det-tool-glyph, .det-tool-not-checked .det-tool-state { color: #a86a12; }
.det-tool-about { font-size: 11px; color: var(--ink-faint); margin-left: 22px; line-height: 1.4; }
.det-tool-reason { font-size: 11px; color: var(--ink-faint); overflow-wrap: anywhere; }
.det-progress-note { display: block; font-size: 11px; color: var(--ink-faint); margin-top: 9px; line-height: 1.5; }

/* Estimated token-usage badge in the Agent-activity detail. */
.agent-tokens {
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 10.5px;
  font-weight: 700; color: var(--accent-ink); background: var(--accent-wash);
  border-radius: 999px; padding: 1px 8px; margin-left: 6px; letter-spacing: .02em;
}
.rule-modal-overlay { position: fixed; inset: 0; z-index: 1100; background: rgba(27,26,24,.34); display: flex; align-items: center; justify-content: center; padding: 24px; }
.rule-modal { width: 100%; max-width: 640px; max-height: 84vh; overflow-y: auto; background: #16130f; color: var(--ink); border-radius: var(--r-md); box-shadow: var(--shadow-pop); padding: 22px 24px; }
.rule-modal-head { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
/* The heading and its close button stay in sight while the text under them scrolls: the heading
   covers the padding of the box it sits in, on the same background. `top` takes the padding off
   too: a browser measures it from inside the padding, so with 0 the heading stood 22px too low,
   over the first line of the text. */
.rule-modal > .rule-modal-head {
  position: sticky; top: -22px; z-index: 2; background: inherit;
  margin: -22px -24px 0; padding: 22px 24px 8px;
}
.rule-modal-id { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 13px; font-weight: 700; color: var(--accent-ink); }
.rule-modal-close { border: none; background: transparent; font-size: 16px; color: var(--ink-soft); cursor: pointer; padding: 2px 6px; }
.rule-modal-close:hover { color: var(--ink); }
/* Work-item detail modal: a prominent top-right close button (the inline ✕ read as too
   subtle next to the title), and a focus-outline reset for chorale's inline-styled pager
   buttons so clicking a page doesn't leave the webview's native focus chrome on them. */
.wi-detail-modal { position: relative; }
.wi-detail-modal .rule-modal-close {
  position: absolute; top: 12px; right: 14px; z-index: 1;
  font-size: 20px; line-height: 1; padding: 6px 11px; border-radius: 8px;
  background: var(--paper); color: var(--ink-soft);
}
.wi-detail-modal .rule-modal-close:hover { background: var(--accent-wash); color: var(--ink); }
.wi-detail-modal .wi-detail-head { padding-right: 44px; }
/* Strip the system webview's native button chrome (beveled/gray / blue focus glow) that
   shows through on chorale's inline-styled pager buttons on initial render AND after
   page-change re-renders.  appearance + box-shadow are not set inline, so this stylesheet
   rule wins and lets chorale's own border/bg/shadow render consistently on every render.
   BUG D: in wry/WebKit, `:focus-visible` may match on mouse clicks (non-standard), so
   the `:focus:not(:focus-visible)` guard never fires.  We also set `:focus` directly so
   the native focus ring is suppressed regardless of how the webview evaluates :focus-visible. */
.chorale-root button {
  -webkit-appearance: none; appearance: none;
  box-shadow: none;   /* kill native focus glow that persists after page-change clicks */
  outline: none;      /* belt-and-suspenders: wry sometimes retains focus outline on re-render */
}
.chorale-root button:focus { outline: none; box-shadow: none; }
.chorale-root button:focus:not(:focus-visible) { outline: none; box-shadow: none; }
.rule-modal-title-row {
  display: flex; align-items: baseline; gap: 10px; flex-wrap: wrap;
  margin: 8px 0 12px;
}
/* Drop the bottom-margin from the title itself — the row wrapper owns it now. */
.rule-modal-title-row .rule-modal-title { margin: 0; }
.rule-modal-title { font-size: 17px; font-weight: 700; color: var(--ink); margin: 8px 0 12px; line-height: 1.35; }

/* ── Verification / provenance badges ───────────────────────────────────────
 *
 * Four rungs of the rule grounding ladder, displayed:
 *   - next to the rule NAME in the rule detail modal (.rule-modal-title-row)
 *   - as a "Provenance" column in all three rule tables (proposed-rules in
 *     onboarding, corpus + applied in the Rules window).
 *
 * Design intent:
 *   verified      -> prominent GREEN checkmark — the one mark that means a human confirmed it.
 *   grounded      -> subtle BLUE pill — cited source, usable, but not human-signed-off yet.
 *   draft         -> muted GRAY italic — AI-generated, de-emphasized; not in the armed set.
 *   needs_recheck -> distinct AMBER warning — was verified, source drifted; needs attention.
 *
 * Hover tooltip carries the source citation for `grounded` / `verified`; the
 * browser's native `title` attribute provides it — no JS needed.
 */
.verif-badge {
  display: inline-block;
  font-size: 10px; font-weight: 700; letter-spacing: .04em;
  text-transform: uppercase; border-radius: 999px;
  padding: 2px 9px; white-space: nowrap;
  /* Tooltip cursor so the user knows there may be hover text. */
  cursor: default;
}

/* verified: GREEN + checkmark — prominent, the gold standard. */
.verif-badge-verified {
  background: #dcfce7; color: #166534; border: 1px solid #bbf7d0;
}

/* grounded: BLUE + circled source-dot (⦿) — cited source, machine-grounded, fully usable.
   The glyph (set in the label) makes grounded a CLEAR table status distinct from the verified
   checkmark and the symbol-less draft / needs-re-check badges, not just a faint blue tint.
   Solid border + saturated text keep it legible at the 10px table size. */
.verif-badge-grounded {
  background: #dbeafe; color: #1e40af; border: 1px solid #93c5fd;
}

/* draft: GRAY + italic — de-emphasized; these are NOT in the armed ruleset. */
.verif-badge-draft {
  background: var(--paper); color: var(--ink-faint);
  border: 1px solid var(--line); font-style: italic;
}

/* needs-recheck: AMBER — was verified, source drifted; does NOT wear the checkmark. */
.verif-badge-needs-recheck {
  background: #fef9c3; color: #854d0e; border: 1px solid #fde68a;
}
/* Full, wrapping explanation text in the finding-detail modal (the row cell truncates). */
.rule-modal-detail { font-size: 13.5px; color: var(--ink-soft); margin: 4px 0 12px; line-height: 1.55; white-space: pre-wrap; }
.rule-modal-meta { display: flex; gap: 8px; flex-wrap: wrap; margin-bottom: 10px; }
.rule-modal-tag { font-size: 11px; font-weight: 600; color: var(--ink-soft); background: var(--paper); border: 1px solid var(--line); border-radius: 6px; padding: 3px 8px; }
.rule-modal-placement { font-size: 12.5px; color: var(--ink-soft); margin: 0 0 16px; line-height: 1.5; }
.rule-modal-note { font-size: 13px; color: var(--ink-soft); font-style: italic; }

/* ── Finding-code-context (docs/design/2026-07-27_finding-code-context.md): the
   enclosing-block "Code context" section of the finding-detail modal. ── */
.finding-ctx { margin: 4px 0 16px; }
.finding-ctx-head { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
.finding-ctx-head .rule-modal-label { margin: 0; }
.finding-ctx-stale { color: #92400e; background: #fde68a; border-color: #fde68a; }
.finding-ctx-note { font-size: 12.5px; color: var(--ink-soft); font-style: italic; }
.finding-ctx-loading, .finding-ctx-degraded { display: flex; flex-direction: column; gap: 4px; }
.finding-ctx-fold { font-size: 11.5px; color: var(--ink-faint); font-style: italic; margin: 4px 0; text-align: center; }
.finding-ctx-pre {
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; line-height: 1.55;
  background: var(--paper); border: 1px solid var(--line); border-radius: 8px;
  padding: 8px 0; margin: 6px 0; max-width: 100%; overflow-x: auto;
}
.finding-ctx-line { display: flex; white-space: pre; }
.finding-ctx-line-hit { background: var(--accent-wash); box-shadow: inset 3px 0 0 var(--accent); }
.finding-ctx-gutter {
  flex: 0 0 auto; min-width: 38px; text-align: right; padding: 0 10px; color: var(--ink-faint);
  user-select: none;
}
.finding-ctx-code { flex: 1 1 auto; padding-right: 12px; color: var(--ink); }
.finding-ctx-toggle {
  font-size: 12px; font-weight: 600; color: var(--accent-ink); background: transparent;
  border: none; cursor: pointer; padding: 4px 0;
}
.finding-ctx-toggle:hover { text-decoration: underline; }
.rule-modal-label { font-size: 11px; font-weight: 700; letter-spacing: .05em; text-transform: uppercase; color: var(--ink-faint); margin: 0 0 8px; }
.rule-modal-opts { display: flex; flex-direction: column; gap: 8px; }
.rule-modal-section { margin: 0 0 16px; }
.rule-modal-question { font-size: 13.5px; color: var(--ink); line-height: 1.55; margin: 0; }
.rule-modal-why { font-size: 12.5px; color: var(--ink-soft); line-height: 1.55; margin: 0; }
.rule-modal-mustchoose { font-size: 12px; font-weight: 600; color: #92400e; background: #fde68a; border-radius: 7px; padding: 6px 10px; margin: 0 0 10px; }
.rule-opt { text-align: left; border: 1px solid var(--line); background: var(--paper); border-radius: 10px; padding: 12px 14px; display: flex; flex-direction: column; gap: 4px; transition: all .15s var(--ease); }
.rule-opt:hover { border-color: var(--accent); }
.rule-opt.on { border-color: var(--accent); background: var(--accent-wash); box-shadow: 0 0 0 1px var(--accent); }
.rule-opt-pick { background: none; border: 0; padding: 0; margin: -12px -14px 0; padding: 12px 14px 4px; font: inherit; color: inherit; text-align: left; cursor: pointer; }
.rule-opt-head { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
.rule-opt-label { font-size: 13.5px; font-weight: 600; color: var(--ink); }
.rule-opt-default-badge { font-size: 10px; font-weight: 800; letter-spacing: .04em; text-transform: uppercase; color: var(--ink-soft); background: var(--accent-wash); border: 1px solid var(--line); border-radius: 999px; padding: 1px 8px; }
.rule-opt-picked-badge { font-size: 10px; font-weight: 800; letter-spacing: .04em; text-transform: uppercase; color: #fff; background: var(--accent); border-radius: 999px; padding: 1px 8px; }
.rule-opt-directive { font-size: 12.5px; color: var(--ink-soft); line-height: 1.5; }
.rule-opt-why { font-size: 12px; color: var(--ink-faint); line-height: 1.5; font-style: italic; margin-top: 2px; }
.pg-create { margin-top: 32px; padding-top: 22px; border-top: 1px solid var(--line); }
.pg-create-row { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; margin: 10px 0; }
.pg-create-row .addressee-input { flex: 1; min-width: 180px; padding: 9px 12px; font-size: 13px; }
/* Drop btn-run's standalone bottom margin so it centers against the name input. */
.pg-create-row .btn-run { margin-bottom: 0; }
.pg-import { margin-top: 6px; }
.cockpit-nav-tab.back { color: var(--accent-ink); font-weight: 600; }
.cockpit-nav-tab.back:hover { background: var(--accent-wash); }
.cockpit-nav-tab.secondary { margin-left: auto; color: var(--ink-faint); font-weight: 600; }
.cockpit-nav-tab.secondary:hover { color: var(--ink-soft); }
.cockpit-nav-tab.secondary.on { color: var(--ink); }

/* ---- local workspace surface ---------------------------------------------- */
.ws-folder { margin: 18px 0 8px; padding: 14px 16px; border: 1px solid var(--line); border-radius: 12px; background: var(--surface); }
.ws-folder-row { display: flex; align-items: center; gap: 14px; flex-wrap: wrap; }
.ws-path { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 13px; color: var(--ink); flex: 1; min-width: 200px; word-break: break-all; }
.ws-path.none { color: var(--ink-faint); font-style: italic; font-family: inherit; }
.ws-hint { font-size: 13px; color: var(--ink-soft); line-height: 1.5; margin: 8px 0; }

/* Project readiness gate (2026-07-01): paused banner + clone-or-link modal. */
.readiness-banner { display: flex; align-items: center; gap: 12px; padding: 12px 16px; margin-bottom: 16px; border: 1px solid var(--warn, #c98a1a); border-radius: 12px; background: rgba(201,138,26,.10); }
.readiness-banner-dot { width: 9px; height: 9px; border-radius: 50%; background: var(--warn, #c98a1a); flex: 0 0 auto; }
.readiness-banner-text { font-size: 13.5px; font-weight: 600; color: var(--ink); flex: 1; }
.readiness-banner-btn { margin-bottom: 0; }
.readiness-gated-hint { color: var(--ink-soft); font-style: italic; }
.readiness-modal .rule-modal-detail { margin-bottom: 12px; }
.readiness-repo { border: 1px solid var(--line); border-radius: 12px; padding: 14px 16px; margin-bottom: 12px; background: var(--surface); }
.readiness-repo-name { font-size: 14px; font-weight: 700; color: var(--ink); font-family: ui-monospace, SFMono-Regular, Menlo, monospace; margin: 0 0 6px; }
.readiness-repo-prompt { font-size: 13px; color: var(--ink-soft); line-height: 1.5; margin: 0 0 12px; }
.readiness-repo-actions { display: flex; gap: 12px; flex-wrap: wrap; }
.readiness-repo-actions .btn-run { margin-bottom: 0; }
.readiness-repo-error { font-size: 12.5px; color: var(--bad, #c0392b); margin: 10px 0 0; font-weight: 600; }
.readiness-modal-foot { display: flex; justify-content: flex-end; margin-top: 4px; }

.ws-project { margin-top: 18px; }
.ws-project-head { display: flex; align-items: flex-start; justify-content: space-between; gap: 16px; padding-bottom: 12px; border-bottom: 1px solid var(--line); margin-bottom: 12px; flex-wrap: wrap; }
.ws-repo { border: 1px solid var(--line); border-radius: 12px; padding: 14px 16px; margin-bottom: 12px; background: var(--surface); }
.ws-repo-head { display: flex; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap; }
.ws-repo-name { font-size: 14px; font-weight: 700; color: var(--ink); font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
.ws-repo-state { font-size: 12.5px; color: var(--ink-faint); }
.ws-repo-state.cloned { color: var(--good); font-weight: 600; }
.ws-repo-path { font-size: 11.5px; color: var(--ink-faint); font-family: ui-monospace, SFMono-Regular, Menlo, monospace; margin: 6px 0 10px; word-break: break-all; }
.ws-repo-actions { display: flex; align-items: flex-end; gap: 12px; flex-wrap: wrap; }
/* Ship (.btn-run) sits in this flex-end action row beside the Branch input + Start-branch button.
   Drop btn-run's standalone bottom margin (meant for solo primaries) so it aligns on the same
   baseline as its neighbours instead of floating up. Same fix pattern as the readiness/onboard rows. */
.ws-repo-actions .btn-run { margin-bottom: 0; }
.ws-branch { width: 180px; }
.ws-title-field { flex: 1; min-width: 180px; }
.ws-repo-dirty { font-size: 12.5px; color: var(--accent-ink); margin: 10px 0 0; }
.ws-repo-pr { font-size: 12.5px; margin: 10px 0 0; }
.ws-repo-pr a { color: var(--accent-ink); }
.ws-repo-msg { font-size: 12.5px; color: var(--ink-soft); margin: 8px 0 0; }
/* ── Client source lifecycle (delete / re-fetch / rescan changes) ───────────────── */
.ws-repo-state.deleted { color: var(--danger-color); font-weight: 600; }
.ws-repo-source { font-size: 12.5px; color: var(--ink-soft); margin: 0 0 10px; }
.ws-repo-source.deleted { color: var(--danger-color); font-weight: 600; margin-bottom: 4px; }
.ws-repo-source.mismatch { color: var(--warning-color); }
.ws-repo-source-summary { font-size: 12px; color: var(--ink-faint); margin: 0 0 10px; }
.ws-source-actions { margin-bottom: 10px; }
.rescan-rules-answer { flex: 1 0 100%; min-width: 0; font-size: 13px; margin: 8px 0; overflow-wrap: anywhere; }
.rescan-rules-answer p { margin: 0 0 6px; }
.rescan-rules-list { margin: 0 0 8px; padding-left: 18px; }
.ws-danger { margin-top: 14px; border-top: 1px dashed var(--line); padding-top: 10px; }
.ws-danger-summary { font-size: 12px; color: var(--ink-faint); cursor: pointer; }
.ws-danger-text { font-size: 12px; color: var(--ink-faint); margin: 8px 0; }
.pg-danger { flex: 1 0 100%; margin-top: 0; }
.src-modal { max-width: 720px; }
.src-plan { list-style: none; margin: 10px 0 4px; padding: 0; font-size: 12.5px; }
.src-plan li { display: flex; gap: 10px; align-items: baseline; padding: 3px 0; border-bottom: 1px solid var(--line); }
.src-plan-label { flex: 0 0 130px; color: var(--ink-soft); }
.src-plan-path { flex: 1; min-width: 0; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11.5px; word-break: break-all; }
.src-plan-counts { flex: 0 0 auto; color: var(--ink-faint); }
.src-plan-total { font-size: 12.5px; font-weight: 600; margin: 6px 0 10px; }
.src-warning { font-size: 12.5px; color: var(--warning-color); margin: 4px 0; }
.src-tick { display: flex; align-items: center; gap: 8px; font-size: 13px; margin: 10px 0; }
.src-method { font-size: 11.5px; color: var(--ink-faint); margin: 8px 0; }
.src-confirm-label { display: block; font-size: 12.5px; margin: 12px 0 6px; }
.src-confirm-input { width: 100%; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
.src-refusal { font-size: 12.5px; color: var(--danger-color); margin: 10px 0 0; }
.src-modal-foot { display: flex; justify-content: flex-end; gap: 10px; margin-top: 16px; }
.src-radio { display: flex; align-items: center; gap: 8px; font-size: 13px; margin: 10px 0 4px; }
.src-destination { font-size: 12px; color: var(--ink-faint); font-family: ui-monospace, SFMono-Regular, Menlo, monospace; margin: 12px 0 0; word-break: break-all; }
.src-record { margin-top: 10px; }
.src-record-text { font-size: 11.5px; line-height: 1.5; background: var(--surface); border: 1px solid var(--line); border-radius: 8px; padding: 12px; max-height: 320px; overflow: auto; white-space: pre-wrap; }
.src-record-actions { display: flex; gap: 10px; margin-top: 8px; }
.scan-block-hint { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; font-size: 12.5px; color: var(--ink-soft); margin: 8px 0; }
.scan-block-link { flex: 0 0 auto; }
.src-fieldset { border: 0; padding: 0; margin: 0; min-width: 0; }
.repo-health-icon.deleted { color: var(--ink-faint); }
.finding-ctx-banner { font-size: 12.5px; color: var(--warning-color); border: 1px solid var(--warning-color); border-radius: 8px; padding: 6px 10px; margin: 0 0 8px; }
.finding-ctx-newer { font-size: 11.5px; color: var(--ink-faint); margin: 6px 0 0; }
.finding-ctx-deleted { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
.ws-project-actions { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
.ws-health { display: flex; gap: 8px; flex-wrap: wrap; margin: 10px 0 4px; }
.ws-health-stat { display: inline-flex; align-items: center; gap: 6px; font-size: 12px; font-weight: 600; padding: 3px 10px; border-radius: 20px; border: 1px solid var(--line); background: var(--surface); color: var(--ink-soft); }
.ws-health-stat.ok   { background: rgba(22,163,74,0.10); border-color: rgba(22,163,74,0.28); color: #4ade80; }
.ws-health-stat.warn { background: rgba(202,138,4,0.14); border-color: rgba(202,138,4,0.30); color: #fbbf24; }
.ws-health-stat.bad  { background: rgba(220,38,38,0.14); border-color: rgba(220,38,38,0.28); color: #f87171; }
.ws-health-dot { width: 7px; height: 7px; border-radius: 50%; background: currentColor; flex-shrink: 0; }

/* Per-repo scope selector: the page shows one repo's slice at a time; this switches which. */
.ws-repo-select { display: flex; align-items: center; gap: 10px; margin-bottom: 12px; }
.ws-repo-select-label { font-size: 12px; font-weight: 700; letter-spacing: .06em; text-transform: uppercase; color: var(--ink-faint); }
.ws-repo-select-input { font: inherit; font-size: 13px; padding: 7px 10px; border: 1px solid var(--line); border-radius: 8px; background: var(--surface); color: var(--ink); min-width: 220px; cursor: pointer; }
.ws-repo-select-input:hover { border-color: var(--accent); }

/* ---- Git panel (issue #37) ------------------------------------------------ */
/* Compact panels that sit beneath the branch+ship row inside each .ws-repo.    */
.git-panel { margin-top: 18px; border-top: 1px solid var(--line-soft); padding-top: 14px; display: flex; flex-direction: column; gap: 14px; }
/* Repo label at the top of the sync/git area, so the scoped repo is evident here too. */
.git-panel-repo { display: flex; align-items: baseline; gap: 6px; }
.git-panel-repo-label { font-size: 11px; font-weight: 700; letter-spacing: .06em; text-transform: uppercase; color: var(--ink-faint); }
.git-panel-repo-name { font-size: 13px; font-weight: 700; color: var(--ink); font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
/* Branch/commit filter inputs: compact, full-width above their list. */
.git-filter-input { width: 100%; box-sizing: border-box; font-size: 12.5px; padding: 6px 10px; }
.git-section { display: flex; flex-direction: column; gap: 8px; }
.git-section-label { font-size: 12px; font-weight: 700; letter-spacing: .08em; text-transform: uppercase; color: var(--ink-faint); margin: 0; }
.git-log-hint { font-weight: 400; text-transform: none; letter-spacing: 0; font-size: 11px; color: var(--ink-faint); }
.git-branch-list { display: flex; flex-wrap: wrap; align-content: flex-start; gap: 6px; max-height: 18rem; overflow-y: auto; }
.git-branch { display: inline-flex; align-items: center; gap: 6px; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; padding: 4px 10px; border: 1px solid var(--line); border-radius: 999px; background: var(--surface); cursor: pointer; transition: border-color .2s var(--ease), background .2s var(--ease); }
.git-branch:hover { border-color: var(--accent); color: var(--accent-ink); }
.git-branch.current { background: var(--accent-wash); border-color: #efd9d0; cursor: default; font-weight: 700; }
.git-branch.current:hover { border-color: #efd9d0; color: var(--ink); }
.git-branch-name { color: inherit; }
.git-branch-current-mark { font-size: 10px; letter-spacing: .04em; font-weight: 700; color: var(--accent-ink); background: #fff; border: 1px solid #efd9d0; border-radius: 999px; padding: 1px 5px; }
.git-new-branch-row { display: flex; align-items: center; gap: 8px; }
.git-new-branch-input { flex: 1; font-size: 13px; padding: 6px 10px; }
.git-commit-row { display: flex; align-items: center; gap: 8px; }
.git-commit-input { flex: 1; font-size: 13px; padding: 6px 10px; }
.git-net-btns { display: flex; gap: 8px; align-items: center; }
.git-log { display: flex; flex-direction: column; gap: 4px; max-height: 280px; overflow-y: auto; }
.git-commit-row-log { display: grid; grid-template-columns: 1fr auto; grid-template-rows: auto auto; column-gap: 8px; row-gap: 2px; padding: 7px 10px; border: 1px solid var(--line-soft); border-radius: var(--r-sm); background: var(--surface); cursor: grab; transition: border-color .15s var(--ease); }
.git-commit-row-log:hover { border-color: var(--line); }
.git-commit-meta { grid-column: 1; grid-row: 1; display: flex; gap: 8px; align-items: baseline; flex-wrap: wrap; }
.git-commit-short { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11px; font-weight: 700; color: var(--accent-ink); }
.git-commit-date { font-size: 11px; color: var(--ink-faint); }
.git-commit-author { font-size: 11px; color: var(--ink-soft); }
.git-commit-subject { grid-column: 1; grid-row: 2; font-size: 12.5px; color: var(--ink); line-height: 1.4; }
.git-cherry-btn { grid-column: 2; grid-row: 1 / 3; align-self: center; font-size: 11px; padding: 4px 8px; white-space: nowrap; }
/* Status bar: one-line summary at the top of the git panel showing branch + sync + dirty state. */
.git-status-bar { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; padding: 7px 10px; border: 1px solid var(--line-soft); border-radius: var(--r-sm); background: var(--paper); }
.git-status-detail { font-size: 12.5px; color: var(--ink-soft); font-family: ui-monospace, SFMono-Regular, Menlo, monospace; flex: 1; min-width: 0; }
/* Pill badges for sync state and dirty flag. */
.git-status-badge { font-size: 10.5px; font-weight: 700; letter-spacing: .04em; padding: 1px 7px; border-radius: 999px; white-space: nowrap; }
.git-status-dirty  { background: rgba(202,138,4,0.12); color: #fbbf24; border: 1px solid rgba(202,138,4,0.35); }
.git-status-sync   { background: #e8f5e9; color: #2e7d32; border: 1px solid #a5d6a7; }
.git-status-ahead  { background: var(--accent-wash); color: var(--accent-ink); border: 1px solid #efd9d0; }
.git-status-behind { background: #f3e8ff; color: #6a1b9a; border: 1px solid #ce93d8; }

/* ---- Rules view: project rules table (T1) + corpus table (T2) ------------- */

/* Toolbar below Table 1 (remove-from-repo action + hint). */
.rules-table-toolbar {
  display: flex; align-items: center; gap: 10px; flex-wrap: wrap;
  margin: 6px 0 16px; padding: 8px 10px;
  border: 1px solid var(--line); border-radius: 8px; background: var(--surface);
}
.rules-table-hint { font-size: 11.5px; color: var(--ink-soft); flex: 1; min-width: 200px; }

/* "Applied to" chips in Table 2 (corpus) — repo names rendered inline in the cell. */
.rule-repo-chip {
  display: inline-block; font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 11px; padding: 1px 6px; border-radius: 999px;
  border: 1px solid var(--line); background: var(--accent-wash); color: var(--accent-ink);
  margin: 0 2px 2px 0;
}
.applied-to-empty { color: var(--ink-faint); font-size: 13px; }

/* Expandable "add-to-repo / go-to" panel below Table 2. */
.add-to-repo-details { margin: 8px 0 16px; }
.add-to-repo-summary {
  font-size: 12.5px; font-weight: 700; color: var(--ink-soft); cursor: pointer;
  padding: 7px 10px; border: 1px solid var(--line); border-radius: 8px;
  background: var(--surface); list-style: none; user-select: none;
}
.add-to-repo-summary:hover { color: var(--ink); border-color: var(--accent); }
.add-to-repo-list {
  margin-top: 4px; border: 1px solid var(--line); border-radius: 8px;
  background: var(--surface); overflow: hidden;
}
.add-to-repo-row {
  display: flex; align-items: center; gap: 10px; padding: 7px 12px; flex-wrap: wrap;
  border-bottom: 1px solid var(--line-soft); font-size: 12.5px;
}
.add-to-repo-row:last-child { border-bottom: none; }
.add-to-repo-rule-id {
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-weight: 700;
  color: var(--accent-ink); white-space: nowrap; min-width: 140px;
}
.add-to-repo-rule-title { color: var(--ink-soft); flex: 1; min-width: 160px; }
.add-to-repo-select {
  border: 1px solid var(--line); background: var(--surface); color: var(--ink);
  font-size: 12px; padding: 4px 8px; border-radius: 7px; cursor: pointer;
  transition: border-color .15s var(--ease);
}
.add-to-repo-select:hover { border-color: var(--accent); }
.go-to-repo-btn {
  white-space: nowrap; font-size: 11.5px; padding: 3px 9px;
}

/* ── Docs view ─────────────────────────────────────────────────────────────── */
.docs-view {
  display: flex; flex-direction: column; height: 100%; padding: 24px 28px; gap: 16px;
}
.docs-body {
  flex: 1; overflow-y: auto; max-width: 860px;
  /* Inherit the chat markdown styling; add comfortable reading padding */
  padding: 20px 24px 88px !important;
  font-size: 14px !important;
  line-height: 1.6 !important;
  border-radius: var(--r-md) !important;
}

/* ---- escalation (blocked routine) styles --------------------------------- */
/* Pill that appears on a routine row when the routine has an open escalation.
   Matches .routine-needs-setup's shape but reads as attention-state rather than
   a neutral warning: uses the full accent so it stands out in the table. */
.routine-blocked {
  display: inline-block;
  margin-left: 8px; padding: 2px 9px; border-radius: 999px;
  font-size: 10.5px; font-weight: 800; letter-spacing: .04em;
  text-transform: uppercase;
  background: var(--accent); color: #fff;
  border: 1px solid var(--accent-ink);
  cursor: pointer;
  transition: background .15s var(--ease);
}
.routine-blocked:hover { background: var(--accent-ink); }

/* The inline review panel that expands under a blocked routine row.
   Mirrors .routine-row.editing's accent-wash background so the pattern reads
   as a consistent "active / expanded" state in the table. */
.escalation-panel {
  background: var(--accent-wash);
  border-bottom: 1px solid color-mix(in srgb, var(--accent) 22%, transparent);
  padding: 16px 20px 20px;
  display: flex; flex-direction: column; gap: 12px;
  animation: slideIn .22s var(--ease) both;
}
.escalation-panel-head {
  display: flex; align-items: baseline; justify-content: space-between; gap: 12px;
}
.escalation-panel-name {
  font-size: 13.5px; font-weight: 700; color: var(--ink); letter-spacing: -.01em;
}
.escalation-panel-id {
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 10.5px; color: var(--ink-faint);
}
.escalation-reason {
  font-size: 12.5px; color: var(--ink-soft); line-height: 1.5;
}
/* The key question the architect needs to answer: deserves visual emphasis. */
.escalation-stopped-for {
  font-size: 14px; font-weight: 600; color: var(--ink); line-height: 1.5;
  background: var(--surface); border: 1px solid var(--line);
  border-left: 3px solid var(--accent);
  border-radius: 0 var(--r-sm) var(--r-sm) 0;
  padding: 10px 14px;
}
.escalation-suggestions-label {
  font-size: 11px; font-weight: 700; letter-spacing: .05em; text-transform: uppercase;
  color: var(--ink-faint); margin: 0 0 6px;
}
.escalation-suggestions { display: flex; flex-direction: column; gap: 6px; }
/* Each suggestion is a click-to-prefill affordance matching .clarify-suggestion. */
.escalation-suggestion {
  text-align: left; border: 1px solid var(--line); background: var(--surface); color: var(--ink);
  font-size: 12.5px; line-height: 1.4; padding: 8px 11px; border-radius: 8px; cursor: pointer;
  transition: border-color .15s var(--ease), background .15s var(--ease);
}
.escalation-suggestion:hover { border-color: var(--accent); background: var(--accent-wash); }
.escalation-answer-row {
  display: flex; flex-direction: column; gap: 8px;
}
.escalation-answer-input {
  width: 100%; box-sizing: border-box;
  border: 1px solid var(--line); border-radius: var(--r-sm); padding: 9px 11px;
  font: inherit; font-size: 13px; color: var(--ink); background: var(--surface);
  resize: vertical; line-height: 1.5;
  transition: border-color .2s var(--ease), box-shadow .2s var(--ease);
}
.escalation-answer-input:focus { outline: none; border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-wash); }
.escalation-submit-row { display: flex; align-items: center; gap: 10px; }
/* Translated directive shown after a successful submit: calm positive feedback. */
.escalation-directive {
  margin-top: 6px; font-size: 12.5px; color: #4ade80; font-weight: 600;
  background: rgba(22,163,74,0.10); border: 1px solid rgba(22,163,74,0.30); border-radius: var(--r-sm);
  padding: 8px 12px; line-height: 1.5;
  animation: slideIn .3s var(--ease) both;
}

/* ---- escalation review conversation (lead-engineer chat) ----------------- */
.escalation-chat-thread {
  display: flex; flex-direction: column; gap: 10px;
  max-height: 320px; overflow-y: auto;
  padding: 10px; border: 1px solid var(--line); border-radius: var(--r-sm);
  background: var(--surface);
}
.escalation-turn { display: flex; flex-direction: column; gap: 3px; }
.escalation-turn-role {
  font-size: 10.5px; font-weight: 700; letter-spacing: .04em; text-transform: uppercase;
  color: var(--ink-faint);
}
.escalation-turn.you .escalation-turn-role { color: var(--accent-ink); }
.escalation-turn-text { font-size: 13px; line-height: 1.55; color: var(--ink); }
/* Markdown from the lead engineer: compact table/code/list styling. */
.escalation-turn-text.md p { margin: 0 0 6px; }
.escalation-turn-text.md p:last-child { margin-bottom: 0; }
.escalation-turn-text.md code {
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px;
  background: var(--accent-wash); padding: 1px 4px; border-radius: 4px;
}
.escalation-turn-text.md pre {
  background: var(--accent-wash); padding: 8px 10px; border-radius: var(--r-sm);
  overflow-x: auto; margin: 0 0 6px;
}
.escalation-turn-text.md ul, .escalation-turn-text.md ol { margin: 0 0 6px; padding-left: 18px; }
.escalation-chat-row { display: flex; flex-direction: column; gap: 8px; }
.escalation-chat-controls { display: flex; align-items: center; gap: 10px; }
.escalation-chat-label {
  font-size: 11px; font-weight: 700; letter-spacing: .05em; text-transform: uppercase;
  color: var(--ink-faint);
}
.escalation-model { max-width: 180px; font-size: 12px; padding: 4px 8px; }
/* The authorize section is visually separated: it's the only control that unblocks. */
.escalation-authorize {
  display: flex; flex-direction: column; gap: 8px;
  margin-top: 4px; padding-top: 12px; border-top: 1px solid var(--line);
}

/* Gate self-check (#14): in-app end-to-end gate-loop GO/NO-GO. */
.gate-selfcheck { margin: 10px 16px 0; padding: 10px 14px; border: 1px solid var(--line); border-radius: 10px; background: var(--surface); }
.gate-selfcheck-head { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
.gate-selfcheck-title { font-weight: 700; font-size: 13px; color: var(--ink); }
.gate-selfcheck-sub { font-size: 12px; color: var(--ink-soft); margin-right: auto; }
.gate-selfcheck-verdict { display: flex; align-items: flex-start; gap: 10px; margin-top: 9px; padding: 8px 11px; border-radius: 8px; }
.gate-selfcheck-verdict.go { background: rgba(60, 138, 76, 0.10); border: 1px solid rgba(60, 138, 76, 0.4); }
.gate-selfcheck-verdict.nogo { background: rgba(212, 51, 43, 0.08); border: 1px solid rgba(212, 51, 43, 0.45); }
.gate-selfcheck-badge { font-weight: 800; font-size: 13px; letter-spacing: .02em; }
.gate-selfcheck-verdict.go .gate-selfcheck-badge { color: #2f7d3f; }
.gate-selfcheck-verdict.nogo .gate-selfcheck-badge { color: #c0392b; }
.gate-selfcheck-lines { display: flex; flex-direction: column; gap: 2px; font-size: 12px; color: var(--ink-soft); }

/* ── Governed-development lifecycle strip (Pillar 2) ─────────────────────── */
.uow-lifecycle {
  display: flex; flex-direction: column; gap: 8px; margin-bottom: 12px;
  padding-bottom: 12px; border-bottom: 1px solid var(--line);
}
.uow-lifecycle-strip {
  display: flex; flex-wrap: wrap; gap: 6px; align-items: center;
}
/* Each stage pip: dim until reached, accented when reached, ringed when current. */
.uow-stage-pip {
  font-size: 10.5px; font-weight: 600; line-height: 1; white-space: nowrap;
  padding: 5px 9px; border-radius: 999px; border: 1px solid var(--line);
  background: var(--paper); color: var(--ink-faint);
}
.uow-stage-pip.reached {
  color: var(--ink); border-color: var(--accent); background: var(--surface);
}
.uow-stage-pip.current {
  color: #fff; background: var(--accent); border-color: var(--accent);
  box-shadow: 0 0 0 2px color-mix(in srgb, var(--accent) 28%, transparent);
}
.uow-lifecycle-actions { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; }
/* The transition action (e.g. Approve decisions) reuses the onboarding `.btn-secondary`
   variant directly — bordered, same geometry as the accent primary run button — so the
   UoW controls and the onboarding page read as one button system. */

/* ── Per-phase run control, inline with the lifecycle steps (Increment 1) ──── */
/* The run control for the ACTIVE phase renders here; it replaces the prior
   phase's control rather than stacking. */
.uow-step-control {
  display: flex; flex-direction: column; gap: 8px;
  padding: 12px; border: 1px solid var(--line); border-radius: 9px;
  background: var(--surface);
}
.uow-step-h {
  font-size: 11px; font-weight: 700; letter-spacing: .05em;
  text-transform: uppercase; color: var(--ink-faint); margin: 0;
}
/* The three per-tier model selects for a development run. */
.uow-tier-grid {
  display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 10px;
}
.uow-tier-field { display: flex; flex-direction: column; gap: 4px; min-width: 0; }
.uow-tier-field .run-model-select { width: 100%; }
/* The run-button + model-select row inside a step control: give the side-by-side
   controls comfortable breathing room (TASK 2). */
.run-control-row { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; }
/* In a side-by-side row, drop btn-run's standalone bottom margin so the primary aligns
   with the model select beside it — same pattern the onboarding action rows use. The
   row's `gap` already provides the comfortable breathing room. */
.run-control-row .btn-run { margin-bottom: 0; }
/* The "Update branch" control's source-branch picker (grouped local/origin). */
.uow-branch-select {
  min-width: 200px; max-width: 360px; padding: 7px 9px;
  border: 1px solid var(--line); border-radius: 8px; font: inherit; font-size: 12px;
  background: var(--surface);
}
/* Per-repo "Update branch" header row: heading label + target-repo identifier. */
.uow-update-branch-repo-header {
  display: flex; align-items: baseline; gap: 10px; flex-wrap: wrap;
}
.uow-update-branch-repo-label {
  font-size: 12px; color: var(--ink-soft);
}
/* Searchable combobox wrapper for the branch picker. */
.uow-branch-combobox { display: flex; flex-direction: column; min-width: 0; }
/* The text input that drives the native datalist filter. */
.uow-branch-input {
  min-width: 200px; max-width: 360px; padding: 7px 9px;
  border: 1px solid var(--line); border-radius: 8px; font: inherit; font-size: 12px;
  background: var(--surface);
}
/* One-time bootstrap escape-hatch toggle on the development run control: a clearly-
   labeled, default-off checkbox that skips ONLY layer-2 for the tool-installing run. */
.uow-bootstrap-toggle {
  display: flex; align-items: flex-start; gap: 8px; cursor: pointer;
  padding: 9px 11px; border: 1px solid var(--line); border-radius: 8px;
  background: var(--paper);
}
.uow-bootstrap-toggle input { margin-top: 2px; flex: none; cursor: pointer; }
.uow-bootstrap-text { display: flex; flex-direction: column; gap: 2px; }
.uow-bootstrap-label { font-size: 12.5px; font-weight: 600; color: var(--ink); }
.uow-bootstrap-hint { font-size: 11.5px; line-height: 1.45; color: var(--ink-faint); }

/* Frozen gate provenance read-out on the UoW panel. */
.uow-provenance {
  display: flex; flex-direction: column; gap: 3px; margin-bottom: 10px;
}
.uow-provenance-val { font-size: 12px; color: var(--ink); }
.uow-provenance-rules { font-size: 11px; color: var(--ink-soft); }
.uow-signoff-row { display: flex; align-items: center; gap: 10px; margin-bottom: 10px; }

/* ── VCS-gate process-rule settings panel (issue #65) ────────────────────── */
.vcs-settings-panel {
  padding: 24px 28px;
  max-width: 760px;
  display: flex;
  flex-direction: column;
  gap: 24px;
  overflow-y: auto;
  overflow-x: hidden;   /* mirrors .credentials-panel fix: suppress implicit h-scrollbar */
}
.vcs-settings-loading {
  padding: 24px;
  color: var(--ink-soft);
  font-size: 14px;
}
.vcs-settings-title {
  margin: 0;
  font-size: 20px;
  font-weight: 600;
  color: var(--ink);
}
.vcs-settings-intro {
  margin: 0;
  font-size: 13px;
  color: var(--ink-soft);
  line-height: 1.5;
}
.vcs-settings-empty-hint {
  margin: 0;
  font-size: 13px;
  color: var(--ink-soft);
  line-height: 1.6;
  background: var(--surface);
  border: 1px dashed var(--line);
  border-radius: var(--r-md);
  padding: 16px 20px;
}
.vcs-settings-rule-section {
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: var(--r-md);
  padding: 16px 20px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.vcs-settings-rule-title {
  margin: 0;
  font-size: 14px;
  font-weight: 600;
  color: var(--ink);
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
}
.vcs-settings-rule-id {
  font-family: ui-monospace, "SFMono-Regular", Consolas, monospace;
  font-size: 12px;
  background: var(--accent-wash);
  color: var(--accent-ink);
  border-radius: var(--r-sm);
  padding: 2px 6px;
}
.vcs-settings-opt-in-badge {
  font-size: 11px;
  font-weight: 500;
  background: var(--line-soft);
  color: var(--ink-soft);
  border-radius: var(--r-sm);
  padding: 2px 6px;
}
.vcs-settings-rule-desc {
  margin: 0;
  font-size: 13px;
  color: var(--ink-soft);
  line-height: 1.5;
}
.vcs-settings-toggle {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 13px;
  color: var(--ink);
  cursor: pointer;
  user-select: none;
}
.vcs-settings-tunables {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding-top: 6px;
}
.vcs-settings-label {
  display: flex;
  flex-direction: column;
  gap: 4px;
  font-size: 12px;
  color: var(--ink-soft);
}
.vcs-settings-input {
  font-size: 13px;
  color: var(--ink);
  background: var(--paper);
  border: 1px solid var(--line);
  border-radius: var(--r-sm);
  padding: 5px 8px;
  width: 160px;
  outline: none;
  transition: border-color .15s var(--ease);
}
.vcs-settings-input:focus {
  border-color: var(--accent);
}
.vcs-settings-input-wide {
  width: 100%;
  max-width: 520px;
}
.vcs-settings-select {
  font-size: 13px;
  color: var(--ink);
  background: var(--paper);
  border: 1px solid var(--line);
  border-radius: var(--r-sm);
  padding: 5px 8px;
  width: 220px;
  outline: none;
  cursor: pointer;
}
.vcs-settings-hint {
  margin: 0;
  font-size: 11px;
  color: var(--ink-faint);
  line-height: 1.5;
}
.vcs-settings-story-id-fmt {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 10px 12px;
  background: var(--paper);
  border: 1px solid var(--line-soft);
  border-radius: var(--r-sm);
}
.vcs-settings-actions {
  display: flex;
  gap: 10px;
  align-items: center;
}
/* Bypass section */
.vcs-settings-bypass-section {
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: var(--r-md);
  padding: 16px 20px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.vcs-settings-textarea {
  font-size: 13px;
  color: var(--ink);
  background: var(--paper);
  border: 1px solid var(--line);
  border-radius: var(--r-sm);
  padding: 6px 8px;
  width: 100%;
  max-width: 520px;
  min-height: 72px;
  resize: vertical;
  outline: none;
  font-family: inherit;
  transition: border-color .15s var(--ease);
}
.vcs-settings-textarea:focus {
  border-color: var(--accent);
}
.vcs-settings-bypass-ok {
  margin: 4px 0 0;
  font-size: 13px;
  color: var(--good);
}
.vcs-settings-bypass-err {
  margin: 4px 0 0;
  font-size: 13px;
  color: #b3261e;
}
.vcs-settings-bypass-record {
  margin: 4px 0 0;
  font-size: 11px;
  font-family: ui-monospace, "SFMono-Regular", Consolas, monospace;
  background: var(--paper);
  border: 1px solid var(--line);
  border-radius: var(--r-sm);
  padding: 8px 10px;
  white-space: pre-wrap;
  word-break: break-all;
  max-height: 200px;
  overflow-y: auto;
}

/* ── Deep security review tier (#55) ──────────────────────────────────── */
.deep-tier-warning {
  color: #b45309;
  font-weight: 500;
}
.deep-tier-panel {
  margin-top: 20px;
  padding: 16px 20px;
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: var(--r-md);
  display: flex;
  flex-direction: column;
  gap: 14px;
}
.deep-tier-heading {
  font-size: 15px;
  font-weight: 600;
  margin: 0;
  color: var(--ink);
}
.deep-tier-disclaimer {
  font-size: 12px;
  color: #b45309;
  background: #fffbeb;
  border: 1px solid #fde68a;
  border-radius: var(--r-sm);
  padding: 10px 12px;
  margin: 0;
  line-height: 1.55;
}
.deep-lens {
  padding: 14px 16px;
  background: var(--paper);
  border: 1px solid var(--line);
  border-radius: var(--r-sm);
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.deep-lens-heading {
  font-size: 14px;
  font-weight: 600;
  margin: 0;
  color: var(--ink);
}
.deep-lens-desc {
  font-size: 12px;
  color: var(--ink-2);
  margin: 0;
}
.deep-lens-disclaimer {
  font-size: 12px;
  color: #b45309;
  margin: 0;
  font-style: italic;
}
.deep-lens-summary {
  font-size: 13px;
  color: var(--ink);
  margin: 0;
  white-space: pre-wrap;
}
.deep-lens-detail {
  font-size: 12px;
  font-family: ui-monospace, "SFMono-Regular", Consolas, monospace;
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: var(--r-sm);
  padding: 10px 12px;
  white-space: pre-wrap;
  overflow-x: auto;
  margin: 0;
}

/* SOC-2 gap table (inside deep-security lens) */
.soc2-gap-table {
  display: flex;
  flex-direction: column;
  gap: 2px;
  font-size: 12px;
}
.soc2-gap-row {
  display: grid;
  grid-template-columns: 80px 160px 72px 1fr 1fr;
  gap: 8px;
  padding: 6px 8px;
  border-radius: var(--r-sm);
  align-items: start;
}
.soc2-gap-row.header {
  font-weight: 600;
  background: var(--surface);
  color: var(--ink-2);
  font-size: 11px;
  text-transform: uppercase;
  letter-spacing: .04em;
}
.soc2-gap-row.soc2-status-gap { background: #fef2f2; }
.soc2-gap-row.soc2-status-partial { background: #fffbeb; }
.soc2-gap-row.soc2-status-met { background: #f0fdf4; }
.soc2-badge-gap { color: #b91c1c; font-weight: 600; }
.soc2-badge-partial { color: #b45309; font-weight: 600; }
.soc2-badge-met { color: #15803d; font-weight: 600; }
.soc2-badge-unknown { color: var(--ink-2); font-style: italic; }
.soc2-col-ctrl { font-family: ui-monospace, "SFMono-Regular", Consolas, monospace; }
.soc2-col-gap { color: #b91c1c; }

/* ── Model tier-map editor (#63) ──────────────────────────────────────── */
.tier-map-editor {
  padding: 14px 16px;
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: var(--r-md);
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.tier-map-heading {
  font-size: 14px;
  font-weight: 600;
  margin: 0;
  color: var(--ink);
}
.tier-map-hint {
  font-size: 12px;
  color: var(--ink-2);
  margin: 0;
}
.tier-map-rows {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.tier-map-row {
  display: grid;
  grid-template-columns: 90px 200px 1fr;
  gap: 10px;
  align-items: center;
}
.tier-map-band-label {
  font-size: 13px;
  font-weight: 600;
  padding: 2px 8px;
  border-radius: var(--r-sm);
  text-align: center;
}
.tier-map-fast { background: rgba(22,163,74,0.18); color: #4ade80; }
.tier-map-balanced { background: rgba(37,99,235,0.18); color: #93c5fd; }
.tier-map-strongest { background: rgba(107,33,168,0.20); color: #c084fc; }
.tier-map-band-desc {
  font-size: 12px;
  color: var(--ink-2);
}
.tier-map-input {
  font-family: ui-monospace, "SFMono-Regular", Consolas, monospace;
  font-size: 12px;
  max-width: 100%;
  width: 100%;
  box-sizing: border-box;
  min-width: 0;
}
/* Tier-chain chain editor: the list of model dropdowns + add/remove controls fits
   within its 1fr grid column by forcing both the chain container and each select
   to stay within the available width. */
.tier-map-chain-row { grid-template-columns: 90px 1fr 1fr; }
.tier-chain-list { display: flex; flex-direction: column; gap: 4px; min-width: 0; max-width: 100%; }
.tier-chain-entry { display: flex; align-items: center; gap: 6px; min-width: 0; }
.tier-chain-select { flex: 1; min-width: 0; max-width: 100%; box-sizing: border-box; }
.tier-chain-input { flex: 1; min-width: 0; max-width: 100%; box-sizing: border-box; }

/* Designer (vision) band color: warm amber to distinguish from logic tiers. */
.tier-map-designer { background: rgba(217,119,6,0.18); color: #fbbf24; }

/* ── Designer (vision) subsection within TierMapEditor ──────────────── */
.tier-map-vision-section {
  margin-top: 16px;
  padding-top: 14px;
  border-top: 1px solid var(--line);
  display: flex;
  flex-direction: column;
  gap: 10px;
}
/* Toggle row for vision-enabled: label + checkbox + hint inline. */
.vision-toggle-row { display: flex; align-items: center; gap: 10px; }

/* ── Info icon (ⓘ) inline hint marker with CSS hover tooltip ────────── */
.info-icon {
  display: inline-block;
  position: relative;   /* anchors the absolutely-positioned .info-tip */
  font-size: 11px;
  color: var(--ink-2);
  cursor: help;
  margin-left: 4px;
  vertical-align: middle;
  opacity: 0.7;
  user-select: none;
}
.info-icon:hover { opacity: 1; color: var(--accent); }
/* Tooltip bubble — hidden by default, appears on hover */
.info-tip {
  display: none;
  position: absolute;
  bottom: calc(100% + 6px);
  left: 50%;
  transform: translateX(-50%);
  background: #1a1715;
  color: var(--ink);
  border: 1px solid var(--line);
  border-radius: var(--r-sm);
  padding: 6px 10px;
  font-size: 11.5px;
  font-style: normal;
  line-height: 1.45;
  white-space: normal;
  max-width: 260px;
  min-width: 120px;
  box-shadow: 0 4px 16px rgba(0,0,0,0.55);
  z-index: 9999;
  pointer-events: none;
  text-align: left;
}
.info-icon:hover .info-tip { display: block; }

/* Step-model label + info-icon wrapper (keeps them inline).
   The label column is wide enough so it never overlaps the select.
   The .step-model-row overrides .tier-map-row's 3-column grid to give the
   label column more room and the select min-width: 0 so it shrinks gracefully. */
.step-model-label-wrap { display: flex; align-items: center; gap: 0; min-width: 0; }
.step-model-row {
  /* Override the default 90px label column — step labels can be longer. */
  grid-template-columns: 160px 1fr;
  gap: 12px;
  flex-wrap: wrap;
}
.step-model-row .tier-map-band-label {
  white-space: normal;
  word-break: break-word;
  text-align: left;
}
.step-model-row .tier-map-input {
  min-width: 0;
  width: 100%;
}

/* ── Model-profile selector (ModelProfileEditor) ──────────────────────── */
/* Each option is its own distinct visual block: label on one line, muted   */
/* description beneath. Clicking the whole label row selects the radio.    */
.profile-selector-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.profile-option {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 10px 12px;
  border: 1px solid var(--line);
  border-radius: var(--r-sm);
  background: var(--paper);
  cursor: pointer;
  transition: border-color .15s var(--ease), background .15s var(--ease);
}
.profile-option:hover { border-color: var(--ink-faint); }
.profile-option-selected {
  border-color: var(--accent);
  background: var(--accent-wash);
}
/* Visually hide the native radio dot while keeping it in the accessibility tree
   and allowing label-click to trigger onchange (display:none disables events
   in some WebKit embeddings; position:absolute + clip is the safe alternative). */
.profile-option input[type="radio"] {
  position: absolute;
  width: 1px;
  height: 1px;
  margin: 0;
  padding: 0;
  overflow: hidden;
  clip: rect(0, 0, 0, 0);
  white-space: nowrap;
  border: 0;
  pointer-events: none;
}
.profile-option-label-row {
  display: flex;
  align-items: center;
  gap: 8px;
}
.profile-option-label {
  font-size: 13.5px;
  font-weight: 600;
  color: var(--ink);
  line-height: 1.2;
}
.profile-option-active-badge {
  font-size: 9.5px;
  font-weight: 800;
  letter-spacing: .06em;
  text-transform: uppercase;
  color: #fff;
  background: var(--accent);
  border-radius: 999px;
  padding: 1px 7px;
}
.profile-option-desc {
  font-size: 12px;
  color: var(--ink-soft);
  line-height: 1.45;
}
.profile-apply-row { margin-top: 4px; }

/* ── Rules-window SETTINGS section label ─────────────────────────────── */
.settings-label {
  margin-top: 20px;
  font-size: 11px;
  font-weight: 700;
  letter-spacing: .07em;
  text-transform: uppercase;
  color: #b45309;
  border-left: 3px solid #b45309;
  padding-left: 8px;
}

/* Settings view section headings ("Cross-project…" / "This project") — a plain <h2> with
   no class rule fell back to the browser default (unstyled, oversized serif). */
.settings-section-heading {
  font-size: 15px;
  font-weight: 700;
  color: var(--ink);
  margin: 26px 0 2px;
}

/* ── pw/cockpit-ui product wave ─────────────────────────────────────── */
/*
 * Feature 2: App-update banner + rule-drift notice
 * Feature 3: Single-rule editor
 * Feature 4: Deep-report export
 * Feature 5: Feature-flag gated affordances
 */

/* App-update banner (Feature 2) — dark amber wash (mirrors .usage-meter-rl), NOT the
   light-blue-on-white Tailwind default this used to render as. */
.app-update-banner {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 8px 16px;
  background: var(--accent-wash);
  border-bottom: 1px solid rgba(202,138,4,0.35);
  font-size: 13px;
  color: var(--ink);
  flex-shrink: 0;
}
.app-update-icon {
  font-size: 16px;
  line-height: 1;
  color: #fbbf24;
}
.app-update-text {
  flex: 1;
}
.app-update-notes {
  font-style: italic;
  color: var(--ink-soft);
  margin-left: 6px;
}
.app-update-link {
  color: #fbbf24;
  text-decoration: underline;
  white-space: nowrap;
}
.app-update-dismiss {
  background: none;
  border: none;
  cursor: pointer;
  font-size: 16px;
  color: var(--ink-faint);
  padding: 0 4px;
  line-height: 1;
}
.app-update-dismiss:hover { color: var(--ink); }

/* Corpus-freshness line of the update banner. The alert reuses .app-update-banner above; the
   never-confirmed note is deliberately small and muted (it is the honest pre-first-sweep
   state of every pack, and must not shout). */
.corpus-freshness-note {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 4px 16px;
  font-size: 12px;
  color: var(--ink-faint);
  flex-shrink: 0;
}

/* Rule-drift notice (Feature 2) */
.drift-notice {
  border: 1px solid #fcd34d;
  border-radius: var(--r-md);
  background: #fffbeb;
  padding: 14px 16px;
  display: flex;
  flex-direction: column;
  gap: 10px;
  margin-bottom: 16px;
}
.drift-notice-header {
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.drift-notice-icon {
  font-size: 16px;
  margin-right: 6px;
}
.drift-notice-title {
  font-size: 14px;
  font-weight: 600;
  color: #92400e;
}
.drift-notice-hint {
  font-size: 12px;
  color: #78350f;
  margin: 0;
}
.drift-entry {
  border: 1px solid #fde68a;
  border-radius: var(--r-sm);
  background: var(--surface);
  padding: 10px 12px;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.drift-entry-head {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}
.drift-entry-id {
  font-family: ui-monospace, "SFMono-Regular", Consolas, monospace;
  font-size: 12px;
  font-weight: 700;
  color: var(--ink);
  background: var(--line-soft);
  padding: 2px 6px;
  border-radius: var(--r-sm);
}
.drift-entry-title {
  font-size: 13px;
  color: var(--ink-soft);
}
.drift-entry-repos {
  font-size: 11px;
  color: var(--ink-faint);
  font-style: italic;
}
.drift-entry-version {
  font-size: 11px;
  color: var(--ink-faint);
}
.drift-update-btn {
  margin-left: auto;
}
.drift-diff {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 10px;
}
.drift-diff-col {
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.drift-diff-label {
  font-size: 11px;
  font-weight: 700;
  text-transform: uppercase;
  letter-spacing: .05em;
  margin: 0;
}
.drift-diff-old .drift-diff-label { color: #b91c1c; }
.drift-diff-new .drift-diff-label { color: #15803d; }
.drift-diff-body {
  font-family: ui-monospace, "SFMono-Regular", Consolas, monospace;
  font-size: 11px;
  white-space: pre-wrap;
  word-break: break-all;
  margin: 0;
  padding: 8px 10px;
  border-radius: var(--r-sm);
  border: 1px solid var(--line);
  background: var(--paper);
  min-height: 60px;
}
.drift-diff-old .drift-diff-body { background: #fef2f2; border-color: #fca5a5; }
.drift-diff-new .drift-diff-body { background: #f0fdf4; border-color: #86efac; }

/* Single-rule editor (Feature 3) */
.single-rule-edit-entry {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 10px 0;
}
.single-rule-edit-select {
  padding: 6px 10px;
  border: 1px solid var(--line);
  border-radius: var(--r-sm);
  background: var(--surface);
  font-size: 13px;
  color: var(--ink);
  min-width: 380px;
  cursor: pointer;
}
.single-rule-editor-overlay {
  position: fixed;
  inset: 0;
  background: rgba(27, 26, 24, 0.45);
  display: flex;
  align-items: center;
  justify-content: center;
  z-index: 300;
}
.single-rule-editor {
  background: var(--surface);
  border-radius: var(--r-lg);
  box-shadow: var(--shadow-pop);
  width: min(680px, 90vw);
  max-height: 80vh;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
.single-rule-editor-head {
  padding: 18px 20px 14px;
  border-bottom: 1px solid var(--line);
}
.single-rule-editor-id-row {
  display: flex;
  align-items: center;
  gap: 10px;
  margin-bottom: 6px;
}
.single-rule-editor-body {
  padding: 16px 20px;
  overflow-y: auto;
  flex: 1;
  display: flex;
  flex-direction: column;
  gap: 16px;
}
.single-rule-editor-actions {
  padding: 12px 20px;
  border-top: 1px solid var(--line);
  display: flex;
  justify-content: flex-end;
  gap: 10px;
}
.single-rule-scope {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.single-rule-scope-btns {
  display: flex;
  gap: 8px;
}
.scope-btn {
  padding: 6px 14px;
  border: 1px solid var(--line);
  border-radius: var(--r-sm);
  background: var(--surface);
  font-size: 13px;
  cursor: pointer;
  color: var(--ink);
  transition: all 150ms var(--ease);
}
.scope-btn:hover { border-color: var(--accent); }
.scope-btn.active {
  background: var(--accent);
  color: #fff;
  border-color: var(--accent);
  font-weight: 600;
}
.single-rule-repo-row {
  display: flex;
  align-items: center;
  gap: 10px;
  margin-top: 6px;
}
.single-rule-repo-label {
  font-size: 13px;
  font-weight: 600;
  color: var(--ink);
  min-width: 90px;
}
.single-rule-options {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

/* Deep-report export panel (Feature 4) */
.deep-export-panel {
  padding: 14px 16px;
  border: 1px solid var(--line);
  border-radius: var(--r-md);
  background: var(--surface);
  display: flex;
  flex-direction: column;
  gap: 8px;
  margin-top: 16px;
}
.deep-export-modal-overlay {
  position: fixed;
  inset: 0;
  background: rgba(27, 26, 24, 0.45);
  display: flex;
  align-items: center;
  justify-content: center;
  z-index: 300;
}
.deep-export-modal {
  background: var(--surface);
  border-radius: var(--r-lg);
  box-shadow: var(--shadow-pop);
  width: min(760px, 90vw);
  max-height: 80vh;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  padding: 20px;
  gap: 12px;
}
.deep-export-modal-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
}
.deep-export-modal-title {
  font-size: 15px;
  font-weight: 700;
  color: var(--ink);
  margin: 0;
}
.deep-export-body {
  flex: 1;
  font-family: ui-monospace, "SFMono-Regular", Consolas, monospace;
  font-size: 12px;
  border: 1px solid var(--line);
  border-radius: var(--r-sm);
  padding: 12px;
  resize: none;
  background: var(--paper);
  color: var(--ink);
  min-height: 400px;
  overflow: auto;
}

/* Feature 5: SOC-2 disabled notice */
.deep-soc2-disabled-notice {
  font-size: 13px;
  color: #6b7280;
  font-style: italic;
  padding: 8px 12px;
  background: var(--line-soft);
  border-radius: var(--r-sm);
  border-left: 3px solid #d1d5db;
  margin: 0;
}

/* ── Governed Development page ──────────────────────────────────────────────
   Two-pane layout: a left nav (Issue Management entry + a card per Unit of Work)
   and a main area that shows the issue-management panel or a UoW's dev controls. */
.govdev { display: grid; grid-template-columns: 260px 1fr; min-height: 0; gap: 0; height: 100%; }
.govdev-nav {
  border-right: 1px solid var(--line); background: var(--rail-tint); padding: 14px;
  display: flex; flex-direction: column; gap: 6px; overflow-y: auto;
  height: 100%; min-height: 0;
}
.govdev-nav-top {
  display: flex; flex-direction: column; gap: 2px; align-items: flex-start; text-align: left;
  border: 1px solid var(--line); background: var(--surface); border-radius: 9px;
  padding: 11px 12px; cursor: pointer;
  transition: border-color .15s var(--ease), box-shadow .15s var(--ease);
}
.govdev-nav-top:hover { border-color: var(--ink-faint); }
.govdev-nav-top.on { border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-wash); }
.govdev-nav-top-title { font-size: 13.5px; font-weight: 700; color: var(--ink); }
.govdev-nav-top-sub { font-size: 11px; color: var(--ink-faint); }
.govdev-nav-label {
  font-size: 10px; font-weight: 800; letter-spacing: .07em; text-transform: uppercase;
  color: var(--ink-faint); margin: 14px 0 4px;
}
.govdev-uow-list { display: flex; flex-direction: column; gap: 6px; }
.govdev-uow-empty { font-size: 12px; color: var(--ink-faint); font-style: italic; margin: 0; }
.govdev-uow-card {
  display: flex; flex-direction: row; gap: 6px; align-items: center; text-align: left;
  border: 1px solid var(--line); background: var(--surface); border-radius: 9px;
  padding: 9px 10px;
  transition: border-color .15s var(--ease), box-shadow .15s var(--ease);
}
.govdev-uow-card:hover { border-color: var(--ink-faint); }
.govdev-uow-card.sel { border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-wash); }
.govdev-uow-cardmain { display: flex; flex-direction: column; gap: 6px; align-items: flex-start; flex: 1; min-width: 0; cursor: pointer; }
.govdev-uow-trash { flex: none; background: none; border: none; cursor: pointer; opacity: .45; font-size: 13px; line-height: 1; padding: 4px 6px; border-radius: 6px; }
.govdev-uow-trash:hover { opacity: 1; background: #fee2e2; }
.govdev-uow-confirm { flex: none; display: flex; align-items: center; gap: 4px; flex-wrap: wrap; }
.govdev-uow-confirm-q { font-size: 10.5px; color: #b91c1c; }
.govdev-uow-confirm-yes { font-size: 10.5px; background: #dc2626; color: #fff; border: none; border-radius: 5px; padding: 3px 7px; cursor: pointer; }
.govdev-uow-confirm-no { font-size: 10.5px; background: var(--surface); color: var(--ink); border: 1px solid var(--line); border-radius: 5px; padding: 3px 7px; cursor: pointer; }
.govdev-uow-title { font-size: 13px; font-weight: 600; color: var(--ink); line-height: 1.3; }
.govdev-uow-meta { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
.govdev-uow-repo {
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 10.5px;
  color: var(--ink-soft); background: var(--paper); border: 1px solid var(--line);
  padding: 1px 6px; border-radius: 5px;
}
.govdev-uow-stage {
  font-size: 10px; font-weight: 700; letter-spacing: .03em; color: var(--accent-ink);
  background: var(--accent-wash); border: 1px solid #e5c9bd; padding: 1px 7px; border-radius: 5px;
}
/* "from inspection" chip on a unit made from an inspection's findings. */
.govdev-uow-source {
  font-size: 10px; color: var(--ink-soft); background: var(--paper);
  border: 1px solid var(--line); padding: 1px 6px; border-radius: 5px;
}
/* Assignee chip on the nav card. */
.govdev-uow-assignee {
  font-size: 10px; color: var(--ink-soft); background: var(--paper);
  border: 1px solid var(--line); padding: 1px 6px; border-radius: 5px;
  max-width: 140px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
}
/* Title row + the "updated on the board" change icon on the nav card. */
.govdev-uow-titlerow { display: flex; align-items: center; gap: 6px; min-width: 0; }
.govdev-uow-changed { font-size: 12px; line-height: 1; flex: none; }
/* Transparent: this sits INSIDE .cockpit-scroll, which already carries the single
   --page-tint. Tinting here too would double-stack and make gov-dev read denser than
   every other page. Letting the .cockpit-scroll tint show through keeps it identical. */
.govdev-main { padding: 18px 22px 88px; overflow-y: auto; min-width: 0; background: transparent; }
.govdev-h { font-size: 17px; font-weight: 700; color: var(--ink); margin: 0 0 14px; }

/* Gear-button row at the top of the govdev left nav. */
.govdev-gear-row { display: flex; justify-content: flex-end; margin-bottom: 6px; }
.govdev-gear-btn { font-size: 12px; gap: 4px; }

/* Project-settings popup (wider than a rule modal; holds tier-map editor). */
.proj-settings-modal { max-width: 560px; }
.proj-settings-scope-note {
  font-size: 12px; color: var(--ink-soft); margin: 6px 0 16px; font-style: italic;
}
.proj-settings-section { margin-top: 16px; padding-top: 16px; border-top: 1px solid var(--line); }

/* Issue Management panel */
.issue-mgmt { max-width: 1000px; }
.issue-conn {
  border: 1px solid var(--line); border-radius: 10px; background: var(--surface);
  padding: 12px 14px; margin-bottom: 14px; display: flex; flex-direction: column; gap: 8px;
}
.issue-conn-line { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
.issue-conn-label { font-size: 11.5px; font-weight: 600; color: var(--ink-soft); min-width: 96px; }
.issue-conn-prov { font-size: 13px; font-weight: 700; color: var(--ink); }
.issue-conn-repos {
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; color: var(--ink);
}
.issue-conn-none { font-size: 12px; color: var(--ink-faint); font-style: italic; }
.issue-pull-row { display: flex; align-items: center; gap: 12px; margin-bottom: 16px; flex-wrap: wrap; }

/* Work-item table (provider-agnostic) */
.wi-table { width: 100%; border-collapse: collapse; border: 1px solid var(--line); border-radius: 10px; overflow: hidden; }
.wi-table thead th {
  text-align: left; font-size: 10.5px; font-weight: 800; letter-spacing: .05em; text-transform: uppercase;
  color: var(--ink-faint); padding: 9px 11px; background: var(--paper); border-bottom: 1px solid var(--line);
}
.wi-row { cursor: pointer; transition: background .12s var(--ease); border-bottom: 1px solid var(--line-soft); }
.wi-row:hover { background: var(--accent-wash); }
.wi-row td { padding: 9px 11px; font-size: 13px; color: var(--ink); vertical-align: middle; }
.wi-col-repo { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11.5px; color: var(--ink-soft); white-space: nowrap; }
.wi-col-num { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; color: var(--ink-soft); white-space: nowrap; }
.wi-col-title { font-weight: 600; }
.wi-col-labels { font-size: 11.5px; color: var(--ink-soft); }
.wi-col-act { text-align: right; white-space: nowrap; }
.wi-state {
  font-size: 9.5px; font-weight: 700; letter-spacing: .04em; padding: 2px 7px; border-radius: 5px;
  text-transform: uppercase;
}
.wi-state.active  { background: rgba(47,95,158,0.20); color: #7ca8e0; }
.wi-state.done    { background: rgba(22,163,74,0.18); color: #4ade80; }
.wi-state.neutral { background: rgba(140,128,117,0.18); color: var(--ink-soft); }

/* Work-item detail */
.wi-detail {
  margin-top: 16px; border: 1px solid var(--line); border-radius: 10px; background: rgba(26,24,22,0.55);
  padding: 14px 16px;
}
.wi-detail-head { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; margin-bottom: 8px; }
.wi-detail-repo { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; color: var(--ink-soft); }
.wi-detail-num { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; color: var(--ink-faint); }
.wi-detail-close { margin-left: auto; border: 1px solid var(--line); background: var(--paper); color: var(--ink-soft); font-size: 12px; padding: 3px 10px; border-radius: 6px; cursor: pointer; }
.wi-detail-close:hover { color: var(--ink); border-color: var(--ink-faint); }
.wi-detail-title { font-size: 15.5px; font-weight: 700; color: var(--ink); margin: 0 0 8px; }
.wi-detail-body { font-size: 13px; color: var(--ink-soft); line-height: 1.5; white-space: pre-wrap; margin: 0 0 10px; }
.wi-detail-body.empty { font-style: italic; color: var(--ink-faint); }
.wi-detail-link { font-size: 12.5px; font-weight: 600; color: var(--accent-ink); text-decoration: none; }
.wi-detail-link:hover { text-decoration: underline; }
.wi-detail-actions { margin-top: 12px; }

/* UoW dev controls */
.uow-dev { max-width: 1400px; }
.uow-dev-head { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; margin-bottom: 4px; }
.uow-dev-repo { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; color: var(--ink-soft); }
.uow-dev-num { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; color: var(--ink-faint); }
/* Assignee label in the UoW detail header. */
.uow-dev-assignee { font-size: 11.5px; color: var(--ink-soft); }
/* "Updated on the board" change affordance in the UoW detail header. */
.uow-dev-changed {
  font-size: 11px; font-weight: 700; color: #b45309; background: #fef3c7;
  border: 1px solid #fcd34d; border-radius: 6px; padding: 2px 8px; cursor: pointer;
}
.uow-dev-changed:disabled { opacity: .6; cursor: default; }
.uow-dev-assign-me { flex: none; }
.uow-dev-title { font-size: 17px; font-weight: 700; color: var(--ink); margin: 0 0 14px; }
.uow-dev-pull-row { display: flex; align-items: center; gap: 12px; margin-bottom: 14px; flex-wrap: wrap; }
.uow-comment { margin-top: 16px; border: 1px solid var(--line); border-radius: 10px; background: rgba(26,24,22,0.55); padding: 14px 16px; }
/* The Post-comment button sits below the composer with breathing room (TASK 2). */
.uow-comment .btn-run { margin-top: 12px; }

/* ── AI story authoring panel (2026-06-22) ─────────────────────────────────── */
.uow-dev-section-h { font-size: 13px; font-weight: 700; color: var(--ink); margin: 18px 0 8px; }
.authoring-chat {
  display: flex; flex-direction: column; gap: 10px;
  border: 1px solid var(--line); border-radius: 10px; background: var(--surface);
  padding: 14px 16px; max-height: 360px; overflow-y: auto;
}
.authoring-msg { display: flex; flex-direction: column; gap: 3px; max-width: 90%; }
.authoring-msg.user { align-self: flex-end; align-items: flex-end; }
.authoring-msg.ai { align-self: flex-start; align-items: flex-start; }
.authoring-msg-role { font-size: 10.5px; font-weight: 700; letter-spacing: .04em; text-transform: uppercase; color: var(--ink-faint); }
.authoring-msg-text {
  margin: 0; font-size: 13.5px; line-height: 1.5; color: var(--ink); white-space: pre-wrap;
  border: 1px solid var(--line); border-radius: 10px; padding: 8px 11px; background: var(--paper);
}
.authoring-msg.user .authoring-msg-text { background: var(--accent-wash); border-color: #e5c9bd; }
.authoring-input-row { display: flex; gap: 10px; align-items: flex-end; margin-top: 10px; }
/* Active-run Stop row: button + Bombe spinner + hint, aligned on one baseline. */
.uow-run-stop-row { display: flex; gap: 10px; align-items: center; margin: 8px 0; }
.authoring-input {
  flex: 1; resize: vertical; font: inherit; font-size: 13.5px; line-height: 1.5; color: var(--ink);
  border: 1px solid var(--line); border-radius: 10px; background: var(--paper); padding: 9px 11px;
}
.authoring-preview {
  margin-top: 16px; border: 1px solid var(--line); border-radius: 10px; background: var(--surface); padding: 14px 16px;
}
.authoring-publish {
  margin-top: 16px; border: 1px solid var(--line); border-radius: 10px; background: var(--surface); padding: 14px 16px;
}
.authoring-publish-row { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; }
.authoring-repo-label { font-size: 12.5px; font-weight: 600; color: var(--ink-soft); }
.authoring-repo-select {
  font: inherit; font-size: 13px; color: var(--ink); border: 1px solid var(--line);
  border-radius: 8px; background: var(--paper); padding: 7px 10px;
}

/* @-mention autocomplete: the composer wrapper is the positioning context so the
   dropdown anchors to the textarea. */
.uow-comment-box { position: relative; }
.uow-mention-dropdown {
  position: absolute; left: 0; right: 0; top: calc(100% + 2px); z-index: 20;
  display: flex; flex-direction: column;
  border: 1px solid var(--line); border-radius: 8px; background: var(--paper);
  box-shadow: 0 6px 18px rgba(0,0,0,.12); overflow: hidden; max-height: 220px; overflow-y: auto;
}
.uow-mention-option {
  text-align: left; font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 12.5px; color: var(--ink); background: transparent; border: 0;
  padding: 7px 11px; cursor: pointer; border-bottom: 1px solid var(--line-soft);
}
.uow-mention-option:last-child { border-bottom: 0; }
.uow-mention-option:hover { background: var(--accent-wash); }

/* Work-item comments thread inside the detail modal. */
.wi-comments { margin-top: 16px; border-top: 1px solid var(--line); padding-top: 12px; }
.wi-comments-h { font-size: 12px; font-weight: 800; letter-spacing: .04em; text-transform: uppercase; color: var(--ink-faint); margin: 0 0 10px; }
.wi-comments-empty { font-style: italic; }
.wi-comment { border: 1px solid var(--line-soft); border-radius: 8px; background: rgba(26,24,22,0.5); padding: 9px 11px; margin-bottom: 8px; }
.wi-comment:last-child { margin-bottom: 0; }
.wi-comment-meta { display: flex; align-items: center; gap: 10px; margin-bottom: 5px; }
.wi-comment-author { font-size: 12.5px; font-weight: 700; color: var(--ink); }
.wi-comment-date { font-size: 11px; color: var(--ink-faint); font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
.wi-comment-body { font-size: 13px; color: var(--ink-soft); line-height: 1.5; }
.wi-comment-body.empty { font-style: italic; color: var(--ink-faint); }

/* =====================================================================
   BombeBg — full Bletchley Bombe machine background layer.
   Ported from docs/plans/camerata_ui_mockup.html (Bletchley !important
   overrides win; base values below match the effective rendered result).
   ===================================================================== */

/* ── Obscuring overlay: sits between the bombe (z-index 0) and the app
   shell (z-index 10+) at z-index 2.  pointer-events:none — never blocks
   clicks.  Idle: strong dark fill so the bombe is visible but very subtle
   and the app content is easy to read.  Running: overlay lightens so the
   bombe glows through more clearly without making text unreadable.  ── */
.bombe-overlay {
  position: fixed;
  inset: 0;
  z-index: 2;
  pointer-events: none;
  background: rgba(16, 13, 11, var(--bombe-overlay-idle-alpha));
  transition: background 0.6s ease;
}
.bombe-overlay.bombe-overlay-running {
  background: rgba(16, 13, 11, var(--bombe-overlay-run-alpha));
}

/* ── Outer wrapper: fixed full-viewport layer, below the app shell ── */
.bombe-bg-machine {
  position: fixed;
  inset: 0;
  z-index: 0;
  overflow: hidden;
  display: flex;
  justify-content: center;
  align-items: center;
  pointer-events: none;
  opacity: 0.5;        /* Bletchley raised value */
  /* Idle: dimmed + drained of colour so the machine reads as "powered down". The .bombe-running
     state (below) brightens + re-saturates it. The transitions make the machine LIGHT UP and GO
     DIM smoothly (powering on/off) instead of snapping on with the spin. */
  filter: brightness(0.72) saturate(0.5);
  transition: opacity 0.8s ease, filter 0.9s ease;
}
.bombe-bg-machine.bombe-running {
  opacity: 0.72;       /* Bletchley raised value */
  filter: brightness(1.06) saturate(1.1);
}

/* ── Cabinet body ── */
.bombe-cabinet {
  width: 1400px;
  height: 750px;
  background-color: #121110;
  /* Vertical steel-beam column dividers */
  background-image:
    linear-gradient(90deg,
      transparent 0px, transparent 180px,
      #2e2a25 180px, #443f38 183px, #2e2a25 186px, #1a1918 190px,
      transparent 190px, transparent 1160px,
      #2e2a25 1160px, #443f38 1163px, #2e2a25 1166px, #1a1918 1170px,
      transparent 1170px
    );
  border: 8px solid #292522;
  border-radius: 8px;
  box-shadow:
    0 35px 90px rgba(0,0,0,0.95),
    inset 0 0 120px rgba(0,0,0,0.95);
  display: grid;
  grid-template-columns: 180px 1fr 180px;
  padding: 24px;
  position: relative;
  contain: layout paint;
}

/* Woven copper wire loom running along the cabinet top */
.bombe-cabinet::after {
  content: '';
  position: absolute;
  top: -16px; left: 30px; right: 30px; height: 16px;
  background:
    repeating-linear-gradient(90deg,
      transparent 0px, transparent 60px,
      #eae3db 60px, #eae3db 63px,
      transparent 63px, transparent 120px),   /* white string ties */
    linear-gradient(to bottom,
      #ea580c 0px,  #ea580c 2px,
      #c2410c 2px,  #c2410c 4px,
      #dc2626 4px,  #dc2626 6px,
      #991b1b 6px,  #991b1b 8px,
      #ea580c 8px,  #ea580c 10px,
      #7f1d1d 10px
    );
  border-radius: 6px;
  opacity: 0.95;
  box-shadow:
    0 4px 8px rgba(0,0,0,0.6),
    inset 0 1px 0 rgba(255,255,255,0.2),
    inset 0 -1px 2px rgba(0,0,0,0.4);
}
/* Glowing loom when running */
.bombe-running .bombe-cabinet::after {
  box-shadow:
    0 0 20px rgba(239,68,68,0.85),
    0 4px 10px rgba(0,0,0,0.6);
}

/* ── Control panels (left / right) ── */
.bombe-panel {
  display: flex;
  flex-direction: column;
  gap: 20px;
  align-items: center;
  padding-top: 20px;
  background-color: #1a1917;
  /* Rivet dots at the four corners */
  background-image:
    radial-gradient(circle at 10px 10px,         #78716c 1.5px, #3c3b37 3px, transparent 4px),
    radial-gradient(circle at calc(100% - 10px) 10px, #78716c 1.5px, #3c3b37 3px, transparent 4px),
    radial-gradient(circle at 10px calc(100% - 10px), #78716c 1.5px, #3c3b37 3px, transparent 4px),
    radial-gradient(circle at calc(100% - 10px) calc(100% - 10px), #78716c 1.5px, #3c3b37 3px, transparent 4px);
  border: 3px solid #2d2925;
  border-radius: 6px;
  box-shadow: inset 0 2px 10px rgba(0,0,0,0.9);
}
.bombe-panel-label {
  font-weight: 800;
  font-size: 10px;
  color: #8c8075;
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  letter-spacing: .06em;
}

/* ── Dial gauges ── */
.bombe-gauge {
  width: 54px; height: 54px;
  border-radius: 50%;
  background: radial-gradient(circle, #fbf7ee 0%, #e5d9bd 75%, #c5b694 100%);
  border: 3.5px solid #2e2b27;
  position: relative;
  box-shadow: inset 0 3px 6px rgba(0,0,0,0.4), 0 2px 4px rgba(0,0,0,0.6);
}
/* Tick-mark ring (semi-transparent conic overlay, masked to edge only) */
.bombe-gauge::before {
  content: '';
  position: absolute;
  top: 2px; left: 2px; right: 2px; bottom: 2px;
  border-radius: 50%;
  background: repeating-conic-gradient(from 220deg, #2e2b27 0deg 2deg, transparent 2deg 20deg);
  -webkit-mask-image: radial-gradient(circle, transparent 70%, black 75%);
  mask-image: radial-gradient(circle, transparent 70%, black 75%);
  opacity: 0.55;
}
.bombe-needle {
  position: absolute;
  bottom: 50%; left: 50%;
  width: 2px; height: 20px;
  background: #b91c1c;
  transform-origin: bottom center;
  transform: rotate(-45deg);
  transition: transform 0.15s ease-out;
}
.bombe-running .bombe-needle {
  animation: gauge-vibe 0.3s infinite alternate;
}
@keyframes gauge-vibe {
  0%   { transform: rotate(10deg); }
  50%  { transform: rotate(20deg); }
  100% { transform: rotate(15deg); }
}

/* ── Cable bundles (vertical looms) ── */
.bombe-cable-bundle {
  width: 14px;
  flex: 1;
  background:
    repeating-linear-gradient(180deg,
      transparent 0px, transparent 40px,
      #eae3db 40px, #eae3db 42px,
      transparent 42px, transparent 80px),   /* white string ties */
    linear-gradient(to right, #ea580c 0px, #dc2626 4px, #7f1d1d 12px);
  border-radius: 4px;
  box-shadow: 3px 0 8px rgba(0,0,0,0.6), inset -1px 0 2px rgba(0,0,0,0.4);
}
.bombe-cable-bundle.right-cables {
  background:
    repeating-linear-gradient(180deg,
      transparent 0px, transparent 40px,
      #eae3db 40px, #eae3db 42px,
      transparent 42px, transparent 80px),
    linear-gradient(to right, #eab308 0px, #ca8a04 4px, #854d0e 12px);
}

/* ── Rotor matrix container ── */
.bombe-rotors-matrix {
  display: flex;
  flex-direction: column;
  gap: 16px;
  padding: 0 16px;
  justify-content: center;
}

/* ── Block backboard (plated dark bakelite) ── */
.bombe-block {
  display: grid;
  grid-template-columns: repeat(12, 1fr);
  gap: 8px;
  padding: 10px;
  background: #151413;
  border: 2px solid #272421;
  border-radius: 6px;
  box-shadow: inset 0 4px 15px rgba(0,0,0,0.9);
}

/* ── Rotor socket ── */
.bg-bombe-rotor {
  width: 58px; height: 58px;
  border-radius: 50%;
  background: #090807;
  border: 3px solid #25221e;
  position: relative;
  box-shadow: inset 0 3px 8px rgba(0,0,0,0.9), 0 2px 4px rgba(0,0,0,0.5);
  display: flex;
  align-items: center;
  justify-content: center;
  overflow: hidden;
  contain: layout paint;
  /* Outer contact pins (26 metallic slits around the rim) */
}
/* Gilded/amber glow when running */
.bombe-running .bg-bombe-rotor {
  border-color: rgba(245,158,11,0.8);
  box-shadow:
    0 0 25px rgba(245,158,11,0.65),
    0 0 10px rgba(245,158,11,0.3),
    inset 0 0 12px rgba(245,158,11,0.25);
}

/* ── Rotor drum (the spinning element — ONE child per socket) ─────────────
   The drum carries all the visual layers as layered backgrounds so no extra
   child elements are needed.  It spins via rotor-clicking-spin when running.
   ── */
.rotor-drum {
  width: 100%; height: 100%;
  border-radius: 50%;
  position: relative;
  will-change: transform;
  /* Layer 1 (topmost): pointer — a thin amber bar at 12 o'clock */
  /* Layer 2: centre hub — a small metallic disc */
  /* Layer 3: outer contacts ring — 26 evenly-spaced white slits */
  /* Layer 4: bakelite base disc (colour comes from row-class below) */
  /* The static initial rotation from --start-angle is applied inline. */
  transform: rotate(var(--start-angle, 0deg));
}

/* ── Drum layer: outer contact-pin ring (26 metallic slits) ── */
.rotor-drum::before {
  content: '';
  position: absolute;
  inset: 0;
  border-radius: 50%;
  background: repeating-conic-gradient(
    from 0deg,
    rgba(255,255,255,0.65) 0deg 2.2deg,
    transparent 2.2deg 13.85deg
  );
  -webkit-mask-image: radial-gradient(circle, transparent 86%, black 88%);
  mask-image: radial-gradient(circle, transparent 86%, black 88%);
  pointer-events: none;
}

/* ── Drum layer: 12 o'clock pointer (amber) — drawn as an after pseudo ── */
.rotor-drum::after {
  content: '';
  position: absolute;
  top: 5px; left: 50%;
  width: 2px; height: 18px;
  margin-left: -1px;
  border-radius: 1px;
  pointer-events: none;
}
.bombe-running .rotor-drum::after {
  box-shadow: 0 0 12px #f97316;
}

/* ── Row-specific bakelite disc colour (backgrounds on the drum itself) ── */
/* Top row: reddish-brown bakelite, brass pointer */
.bombe-row-top .rotor-drum {
  background:
    /* pointer bar */
    linear-gradient(to bottom, #ca8a04 0%, #a16207 100%)
      no-repeat center top / 2px 18px,
    /* centre hub metallic disc */
    radial-gradient(circle at 35% 35%, #fff 0%, #cbd5e1 55%, #64748b 100%)
      no-repeat center / 18px 18px,
    /* bakelite disc */
    radial-gradient(circle, #732218 0%, #400f08 100%)
      no-repeat center / calc(100% - 6px) calc(100% - 6px),
    /* outer socket (background of the drum itself is the socket colour) */
    transparent;
}
/* Middle row: cream/yellowish bakelite, dark-brown pointer */
.bombe-row-mid .rotor-drum {
  background:
    linear-gradient(to bottom, #451a03 0%, #1c0a00 100%)
      no-repeat center top / 2px 18px,
    radial-gradient(circle at 35% 35%, #fff 0%, #cbd5e1 55%, #64748b 100%)
      no-repeat center / 18px 18px,
    radial-gradient(circle, #ecdcb7 0%, #b59f6b 100%)
      no-repeat center / calc(100% - 6px) calc(100% - 6px),
    transparent;
}
/* Bottom row: crimson bakelite, brass pointer */
.bombe-row-bot .rotor-drum {
  background:
    linear-gradient(to bottom, #ca8a04 0%, #a16207 100%)
      no-repeat center top / 2px 18px,
    radial-gradient(circle at 35% 35%, #fff 0%, #cbd5e1 55%, #64748b 100%)
      no-repeat center / 18px 18px,
    radial-gradient(circle, #7e1e12 0%, #450c05 100%)
      no-repeat center / calc(100% - 6px) calc(100% - 6px),
    transparent;
}

/* ── Rotor spin animation ──
   The animation is ALWAYS applied but PAUSED when idle via animation-play-state. CSS preserves an
   animation's progress across pause/resume, so each rotor FREEZES at its current angle when
   processing stops and RESUMES from that exact position when it starts again — the knob positions
   persist across run/stop cycles instead of snapping back to the start angle. .bombe-running only
   flips the play-state to running. */
@keyframes rotor-clicking-spin {
  from { transform: rotate(var(--start-angle, 0deg)); }
  to   { transform: rotate(calc(var(--start-angle, 0deg) + 360deg)); }
}
.rotor-drum {
  animation-name: rotor-clicking-spin;
  animation-timing-function: steps(26, end);
  animation-iteration-count: infinite;
  animation-play-state: paused;
  /* animation-duration is set inline (0.9s / 26s / 78s per row) */
}
.bombe-running .rotor-drum {
  animation-play-state: running;
}

/* ── Status LEDs ── */
.bombe-status-leds {
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.bombe-led-bulb {
  width: 12px; height: 12px;
  border-radius: 50%;
  background: #3f1712;
  border: 2.5px solid #6b5a3e;
  box-shadow: inset 0 1px 3px rgba(0,0,0,0.8);
  transition: all 0.3s;
}
.bombe-led-bulb.active {
  background: #f97316;
  border-color: #8f7956;
  box-shadow:
    0 0 15px #f97316,
    0 0 5px #f97316,
    inset 0 1px 0 rgba(255,255,255,0.4);
}
/* LED flicker keyframe (missing from the mockup — defined here as an opacity pulse) */
@keyframes led-flicker {
  0%   { opacity: 0.65; }
  40%  { opacity: 1.0; }
  70%  { opacity: 0.80; }
  100% { opacity: 0.95; }
}
.bombe-running .bombe-led-bulb:nth-child(1) {
  animation: led-flicker 0.6s infinite alternate;
}
.bombe-running .bombe-led-bulb:nth-child(2) {
  animation: led-flicker 0.4s infinite alternate-reverse 0.2s;
}
.bombe-running .bombe-led-bulb:nth-child(3) {
  animation: led-flicker 0.8s infinite alternate 0.4s;
}

/* ── App shell sits above both the bombe layer (z-index 0) and the
   obscuring overlay (z-index 2), so app content is always readable ── */
.app-root {
  position: relative;
  z-index: 10;
}

/* ── OpenRouter provider-safety: testing-mode warning banner (Pass 2 §4) ──
   Global chrome, mounted once in App (main.rs) as a top-level sibling — NOT
   inside any per-screen component — so it renders identically no matter
   which cockpit view is active. Fixed at the very top of the viewport, above
   EVERYTHING else (including the toast host, the highest z-index otherwise
   in the app) so it can never be obscured. Non-dismissible: no close button,
   by design — it disappears only when safe_mode turns back on. */
.testing-mode-banner {
  position: fixed;
  top: 0;
  left: 0;
  right: 0;
  z-index: 2147483001;
  padding: 8px 16px;
  background: var(--danger-color, #dc2626);
  color: #fff;
  font-size: 13px;
  font-weight: 700;
  letter-spacing: 0.01em;
  text-align: center;
  box-shadow: 0 2px 10px rgba(0,0,0,0.35);
}

/* ═══════════════════════════════════════════════════════════════════════════
   BLETCHLEY COMPONENT THEME — ports the effective mockup CSS onto the app's
   actual class names.  Palette vars are already in :root above; this section
   adds per-component styling that was missing.  The trailing .app-root block
   below is intentionally omitted here (it lives above this comment block).
   ═══════════════════════════════════════════════════════════════════════════ */

/* ── Buttons ──────────────────────────────────────────────────────────────
   The mockup's Bletchley override turns all .btn variants into bakelite /
   cast-iron panels with a bevel border and glossy ::after highlight.
   The app uses: .btn-run (primary amber), .btn-secondary, .btn-stop,
   .btn-restart, .btn-run-sm, .btn-edit-sm, .btn-delete-sm.
   We also introduce .btn-solid-primary / .btn-solid-success / .btn-solid-danger
   / .btn-outline / .btn-danger-outline that map to the mockup's named variants.
   ─────────────────────────────────────────────────────────────────────── */

/* Shared aero geometry: all action buttons get overflow:hidden so ::after
   can clip cleanly, and position:relative for the pseudo-element stacking. */
.btn-run, .btn-secondary, .btn-stop, .btn-restart,
.btn-run-sm, .btn-edit-sm, .btn-delete-sm,
.btn-solid-primary, .btn-solid-success, .btn-solid-danger,
.btn-outline, .btn-danger-outline, .onboard-cta {
  position: relative;
  overflow: hidden;
}

/* Top-highlight pseudo-element (glossy aero sheen) */
.btn-run::after, .btn-secondary::after, .btn-stop::after, .btn-restart::after,
.btn-run-sm::after, .btn-edit-sm::after, .btn-delete-sm::after,
.btn-solid-primary::after, .btn-solid-success::after, .btn-solid-danger::after,
.btn-outline::after, .btn-danger-outline::after, .onboard-cta::after {
  content: '';
  position: absolute;
  top: 1px; left: 1px; right: 1px;
  height: 35%;
  background: linear-gradient(to bottom, rgba(255,255,255,0.10) 0%, rgba(255,255,255,0) 100%);
  border-radius: 3px 3px 0 0;
  pointer-events: none;
}

/* Primary amber run button — the Bletchley industrial look */
.btn-run {
  background: linear-gradient(180deg, var(--accent) 0%, var(--accent-ink) 100%);
  border: 2px solid var(--accent-ink);
  border-top-color: var(--accent);
  border-bottom-color: #7a5200;
  box-shadow: 0 3px 8px rgba(0,0,0,0.45), inset 0 1px 0 rgba(255,255,255,0.12);
  text-shadow: 0 1px 2px rgba(0,0,0,0.5);
}
.btn-run:hover:not(:disabled):not([aria-disabled="true"]) {
  background: linear-gradient(180deg, #dba012 0%, var(--accent-ink) 100%);
  box-shadow: 0 5px 14px rgba(0,0,0,0.5), inset 0 1px 0 rgba(255,255,255,0.14);
}
.btn-run:active:not(:disabled):not([aria-disabled="true"]) {
  background: linear-gradient(180deg, #a16207 0%, #7a5200 100%);
  border-top-color: #7a5200;
  border-bottom-color: var(--accent-ink);
  transform: translateY(1px);
  box-shadow: 0 1px 3px rgba(0,0,0,0.4), inset 0 2px 5px rgba(0,0,0,0.5);
}

/* Secondary bordered button */
.btn-secondary {
  background: linear-gradient(180deg, #2a2825 0%, #1c1a18 100%);
  border: 2px solid #3a3530;
  border-top-color: #4a4540;
  border-bottom-color: #0c0b0a;
  color: var(--ink);
  box-shadow: 0 2px 6px rgba(0,0,0,0.45), inset 0 1px 0 rgba(255,255,255,0.06);
}
.btn-secondary:hover:not(:disabled) {
  background: linear-gradient(180deg, #333028 0%, #242220 100%);
  border-color: var(--accent-ink);
  color: var(--accent-ink);
  box-shadow: 0 4px 10px rgba(0,0,0,0.5), inset 0 1px 0 rgba(255,255,255,0.08);
}
.btn-secondary.danger:hover:not(:disabled) {
  border-color: var(--danger-color);
  color: var(--danger-color);
}

/* Stop / cancel button */
.btn-stop {
  background: linear-gradient(180deg, #2a2825 0%, #1c1a18 100%);
  border: 2px solid rgba(185,28,28,0.5);
  border-top-color: rgba(220,38,38,0.5);
  border-bottom-color: rgba(100,10,10,0.7);
  color: #f87171;
  box-shadow: 0 2px 6px rgba(0,0,0,0.45);
}
.btn-stop:hover:not(:disabled) {
  border-color: var(--danger-color);
  color: #ef4444;
  background: linear-gradient(180deg, #2f1a1a 0%, #1f1010 100%);
}

/* Small restart / "quiet action" button */
.btn-restart {
  background: linear-gradient(180deg, #2a2825 0%, #1c1a18 100%);
  border: 2px solid #3a3530;
  border-top-color: #4a4540;
  border-bottom-color: #0c0b0a;
  color: var(--ink-soft);
  font-size: 12px;
  font-weight: 600;
  padding: 5px 12px;
  border-radius: 7px;
  box-shadow: 0 2px 5px rgba(0,0,0,0.4), inset 0 1px 0 rgba(255,255,255,0.05);
}
.btn-restart:hover {
  border-color: var(--accent-ink);
  color: var(--accent-ink);
  background: linear-gradient(180deg, #333028 0%, #242220 100%);
}

/* Small run button variant */
.btn-run-sm {
  background: linear-gradient(180deg, var(--accent) 0%, var(--accent-ink) 100%);
  border: 2px solid var(--accent-ink);
  border-top-color: var(--accent);
  border-bottom-color: #7a5200;
  box-shadow: 0 2px 5px rgba(0,0,0,0.4);
}
.btn-run-sm:hover { background: linear-gradient(180deg, #dba012 0%, var(--accent-ink) 100%); }

/* Small edit / inline action button */
.btn-edit-sm {
  background: linear-gradient(180deg, #2a2825 0%, #1c1a18 100%);
  border: 2px solid #3a3530;
  border-top-color: #4a4540;
  border-bottom-color: #0c0b0a;
  color: var(--ink);
  box-shadow: 0 2px 4px rgba(0,0,0,0.4);
}
.btn-edit-sm:hover {
  border-color: var(--accent-ink);
  color: var(--accent-ink);
  background: linear-gradient(180deg, #333028 0%, #242220 100%);
}

/* Small delete button */
.btn-delete-sm {
  background: linear-gradient(180deg, #2a2825 0%, #1c1a18 100%);
  border: 2px solid #3a3530;
  border-top-color: #4a4540;
  border-bottom-color: #0c0b0a;
  color: var(--ink-soft);
  box-shadow: 0 2px 4px rgba(0,0,0,0.4);
}
.btn-delete-sm:hover { border-color: var(--danger-color); color: var(--danger-color); }
.btn-delete-sm.confirm { background: linear-gradient(180deg, #b91c1c 0%, #7f1d1d 100%); border-color: #b91c1c; color: #fff; }

/* Named button variants (for new components and the Re-emit button) */
.btn-solid-primary {
  background: linear-gradient(180deg, var(--accent) 0%, var(--accent-ink) 100%);
  border: 2px solid var(--accent-ink);
  border-top-color: var(--accent);
  border-bottom-color: #7a5200;
  color: #fff;
  text-shadow: 0 1px 2px rgba(0,0,0,0.5);
  box-shadow: 0 3px 8px rgba(0,0,0,0.45), inset 0 1px 0 rgba(255,255,255,0.12);
  font-size: 13px; font-weight: 700; padding: 9px 16px; border-radius: 7px; cursor: pointer;
}
.btn-solid-primary:hover:not(:disabled) {
  background: linear-gradient(180deg, #dba012 0%, var(--accent-ink) 100%);
  box-shadow: 0 5px 14px rgba(0,0,0,0.5);
}
.btn-solid-primary:active:not(:disabled) { transform: translateY(1px); box-shadow: 0 1px 3px rgba(0,0,0,0.4); }
.btn-solid-primary:disabled { opacity: 0.45; cursor: not-allowed; }

.btn-solid-success {
  background: linear-gradient(180deg, #16a34a 0%, #15803d 100%);
  border: 2px solid #166534;
  border-top-color: #22c55e;
  border-bottom-color: #14532d;
  color: #fff;
  text-shadow: 0 1px 2px rgba(0,0,0,0.4);
  box-shadow: 0 3px 8px rgba(0,0,0,0.4), inset 0 1px 0 rgba(255,255,255,0.12);
  font-size: 13px; font-weight: 700; padding: 9px 16px; border-radius: 7px; cursor: pointer;
}
.btn-solid-success:hover:not(:disabled) {
  background: linear-gradient(180deg, #22c55e 0%, #16a34a 100%);
  box-shadow: 0 5px 12px rgba(22,163,74,0.35);
}

.btn-solid-danger {
  background: linear-gradient(180deg, #b91c1c 0%, #7f1d1d 100%);
  border: 2px solid #b91c1c;
  border-top-color: #dc2626;
  border-bottom-color: #450a0a;
  color: #fff;
  text-shadow: 0 1px 2px rgba(0,0,0,0.5);
  box-shadow: 0 3px 8px rgba(0,0,0,0.5), inset 0 1px 0 rgba(255,255,255,0.15);
  font-size: 13px; font-weight: 700; padding: 9px 16px; border-radius: 7px; cursor: pointer;
}
.btn-solid-danger:hover:not(:disabled) {
  background: linear-gradient(180deg, #dc2626 0%, #991b1b 100%);
  box-shadow: 0 5px 14px rgba(185,28,28,0.45);
}

.btn-outline {
  background: linear-gradient(180deg, #2a2825 0%, #1c1a18 100%);
  border: 2px solid #3a3530;
  border-top-color: #4a4540;
  border-bottom-color: #0c0b0a;
  color: var(--ink-soft);
  box-shadow: inset 0 1px 0 rgba(255,255,255,0.06);
  font-size: 13px; font-weight: 700; padding: 9px 16px; border-radius: 7px; cursor: pointer;
}
.btn-outline:hover:not(:disabled) {
  border-color: var(--accent-ink);
  color: var(--accent-ink);
  background: linear-gradient(180deg, #333028 0%, #242220 100%);
}

.btn-danger-outline {
  background: linear-gradient(180deg, #2a2825 0%, #1c1a18 100%);
  border: 2px solid rgba(185,28,28,0.4);
  border-top-color: rgba(220,38,38,0.5);
  border-bottom-color: rgba(80,10,10,0.6);
  color: #f87171;
  box-shadow: 0 2px 5px rgba(0,0,0,0.4);
  font-size: 13px; font-weight: 700; padding: 9px 16px; border-radius: 7px; cursor: pointer;
}
.btn-danger-outline:hover:not(:disabled) {
  border-color: var(--danger-color);
  color: #ef4444;
  background: linear-gradient(180deg, #2f1a1a 0%, #1f1010 100%);
}

/* ── Glass / card surfaces ───────────────────────────────────────────────
   The mockup adds "silver rivet" corner dots and a heavier cast-iron border
   to every card surface.  App classes: .pg-card, .card, .live-run, .sups-panel,
   .custom-rules, .audit-cost, .fix-panel, .uow-panel, .uow-step-control.
   ─────────────────────────────────────────────────────────────────────── */

/* Rivet pattern shared by all card surfaces */
.pg-card,
.live-run,
.sups-panel,
.audit-cost,
.fix-panel,
.uow-step-control {
  border-width: 2px;
  border-color: var(--line);
  box-shadow:
    0 12px 30px rgba(0,0,0,0.65),
    inset 0 1px 0 rgba(255,255,255,0.04),
    inset 0 -1px 3px rgba(0,0,0,0.45);
  background-image:
    radial-gradient(circle at 10px 10px, #57534e 2px, #2e2a25 3.5px, transparent 4.5px),
    radial-gradient(circle at calc(100% - 10px) 10px, #57534e 2px, #2e2a25 3.5px, transparent 4.5px),
    radial-gradient(circle at 10px calc(100% - 10px), #57534e 2px, #2e2a25 3.5px, transparent 4.5px),
    radial-gradient(circle at calc(100% - 10px) calc(100% - 10px), #57534e 2px, #2e2a25 3.5px, transparent 4.5px);
  background-repeat: no-repeat;
  background-size: 100% 100%;
}

/* Project-gate card gets a hover lift */
.pg-card:hover {
  border-color: var(--accent-ink);
  box-shadow:
    0 16px 40px rgba(0,0,0,0.75),
    inset 0 1px 0 rgba(255,255,255,0.06),
    0 0 0 1px var(--accent-ink);
  transform: translateY(-2px);
  transition: all 0.25s var(--ease);
}
.pg-card { transition: all 0.25s var(--ease); }

/* ── Forms (inputs, selects, textareas) ──────────────────────────────────
   The mockup themes all form controls as "terminal slot lines": inset shadow,
   near-black bg, copper-orange focus glow, monospace font.
   App uses: .addressee-input, .alt-select, .onboard-repos-input, the generic
   input / select / textarea elements in cockpit forms.
   ─────────────────────────────────────────────────────────────────────── */

input:not([type="checkbox"]):not([type="radio"]):not([type="range"]),
textarea,
select {
  background-color: #11100f;
  border: 2px solid var(--line);
  border-top-color: #0b0a0a;
  border-left-color: #0b0a0a;
  color: var(--ink);
  font-family: "Courier Prime", ui-monospace, SFMono-Regular, Menlo, monospace;
  border-radius: 4px;
  box-shadow: inset 0 2px 4px rgba(0,0,0,0.7);
  transition: border-color .2s var(--ease), box-shadow .2s var(--ease);
}
input:not([type="checkbox"]):not([type="radio"]):not([type="range"]):focus,
textarea:focus,
select:focus {
  border-color: var(--warning-color);
  outline: none;
  box-shadow: 0 0 5px rgba(234,88,12,0.35), inset 0 2px 4px rgba(0,0,0,0.7);
}

/* Single-choice selects draw their own caret. The native caret is painted by the platform theme
   and its position moved by about two pixels between two runs on one machine and one Chrome, which
   broke the pixel-exact visual check on every state with a select. With the native appearance
   dropped the caret is two diagonal strokes in the ink colour (a 10 x 5 px chevron, 2 px from the
   right padding edge, as the native one sat), so the app, the review gallery and the baselines
   render the same on every machine. The selector is (0,2,1) in specificity on purpose, above any one-class rule:
   the component rules above and below set `background:` shorthands that would wipe the caret
   image, and only `background-image` is set here, so their colours stay. List boxes (`multiple`,
   `size`) have no caret and keep the platform's. Dropping the native appearance also makes each
   select about 2 px shorter and starts its text about 4 px further left, so content below a
   select sits a few pixels higher than with the native control (up to 8 px on the settings page).
   Without the native arrow a disabled select had no visible cue left, hence the dimming rule. */
select:not([multiple]):not([size]) {
  -webkit-appearance: none;
  appearance: none;
  padding-right: 24px;
  background-image:
    linear-gradient(to top right, transparent calc(50% - 0.75px), var(--ink) calc(50% - 0.75px), var(--ink) calc(50% + 0.75px), transparent calc(50% + 0.75px)),
    linear-gradient(to top left, transparent calc(50% - 0.75px), var(--ink) calc(50% - 0.75px), var(--ink) calc(50% + 0.75px), transparent calc(50% + 0.75px));
  background-repeat: no-repeat;
  background-size: 5px 5px;
  background-position: right 7px center, right 2px center;
}
select:not([multiple]):not([size]):disabled {
  opacity: .55;
  cursor: default;
}

/* ── Global header ────────────────────────────────────────────────────────
   The cockpit's top bar / topbar maps to the app's .cockpit-topbar.
   The brand panel is .topbar-brand and nav tabs are .cockpit-nav-tab.
   ─────────────────────────────────────────────────────────────────────── */

.cockpit-topbar {
  background: #1b1a18;
  border-bottom: 3px solid var(--line);
  box-shadow: 0 4px 15px rgba(0,0,0,0.55);
  position: relative;
}
/* Red-orange cable harness running along header top */
.cockpit-topbar::before {
  content: '';
  position: absolute;
  top: 0; left: 0; right: 0; height: 4px;
  background: repeating-linear-gradient(
    90deg,
    #dc2626 0px, #dc2626 8px,
    #ea580c 8px, #ea580c 16px,
    #991b1b 16px, #991b1b 24px
  );
  box-shadow: 0 1px 3px rgba(0,0,0,0.45);
  pointer-events: none;
}

.topbar-brand {
  font-family: "Courier Prime", ui-monospace, monospace;
  font-weight: 700;
  color: var(--ink);
  letter-spacing: 0.03em;
}

/* ── Cockpit nav tabs ─────────────────────────────────────────────────────
   .cockpit-nav acts as the toolbar under the topbar.
   .cockpit-nav-tab are the individual clickable tabs.
   ─────────────────────────────────────────────────────────────────────── */

.cockpit-nav {
  background: #1a1917;
  border-bottom: 2px solid var(--line);
}

.cockpit-nav-tab {
  font-family: "Courier Prime", ui-monospace, monospace;
  font-weight: 700;
  color: var(--ink-soft);
  border-radius: 3px;
  transition: color .15s var(--ease), background .15s var(--ease), border-color .15s var(--ease);
  border-bottom: 3px solid transparent;
}
.cockpit-nav-tab:hover { color: var(--ink); background: rgba(255,255,255,0.04); }
.cockpit-nav-tab.on {
  color: var(--accent);
  border-bottom-color: var(--accent);
  background: rgba(0,0,0,0.2);
  box-shadow: none;
}

/* ── UoW sidebar (cockpit left pane) ──────────────────────────────────────
   The app's cockpit body is .cockpit-body with .cockpit-rail as the left
   sidebar.  .spine-item are the UoW story items.
   ─────────────────────────────────────────────────────────────────────── */

.cockpit-rail {
  background: var(--rail-tint);
  border-right: 2px solid var(--line);
}

.spine-item {
  background: rgba(0,0,0,0.18);
  border: 2px solid var(--line);
  border-radius: 4px;
  box-shadow: 0 2px 6px rgba(0,0,0,0.22);
  position: relative;
  transition: border-color .2s var(--ease), box-shadow .2s var(--ease), transform .2s var(--ease);
}
.spine-item::before {
  content: '';
  position: absolute;
  top: 0; left: 0; right: 0; height: 35%;
  background: linear-gradient(to bottom, rgba(255,255,255,0.04) 0%, rgba(255,255,255,0) 100%);
  pointer-events: none;
  border-radius: 3px 3px 0 0;
}
.spine-item:hover {
  border-color: var(--accent-ink);
  transform: translateY(-1px);
  box-shadow: 0 4px 12px rgba(0,0,0,0.35);
}
.spine-item.sel {
  background: linear-gradient(135deg, rgba(80,50,0,0.45) 0%, rgba(40,25,0,0.35) 100%);
  border-color: var(--accent);
  box-shadow: 0 4px 14px rgba(0,0,0,0.3), inset 0 1px 0 rgba(255,255,255,0.04);
}

/* UoW phase tags */
.spine-badge {
  font-family: "Courier Prime", ui-monospace, monospace;
  font-weight: 700;
  text-transform: uppercase;
  border-radius: 3px;
  box-shadow: 1px 1px 3px rgba(0,0,0,0.5);
  letter-spacing: 0.04em;
}
.spine-badge.neutral, .topbar-status.neutral { background: #2e2a25; color: var(--ink-soft); border: 1px solid var(--line); }
.spine-badge.active, .topbar-status.active   { background: rgba(202,138,4,0.18); color: var(--accent); border: 1px solid var(--accent-ink); }
.spine-badge.warn, .topbar-status.warn       { background: rgba(234,88,12,0.15); color: #fbbf24; border: 1px solid rgba(234,88,12,0.4); }
.spine-badge.done, .topbar-status.done       { background: rgba(22,163,74,0.15); color: #86efac; border: 1px solid rgba(22,163,74,0.35); }
.spine-badge.block, .topbar-status.block     { background: #3f0f0a; color: #fca5a5; border: 1px solid #b91c1c; }

/* ── Onboarding option cards ──────────────────────────────────────────────
   App uses .onboard-path cards for the "browse / quick" options.
   ─────────────────────────────────────────────────────────────────────── */

.onboard-path {
  background: var(--glass-bg);
  border: 2px solid var(--glass-border);
  border-radius: 5px;
  box-shadow: var(--glass-shadow);
  position: relative;
  transition: border-color .25s var(--ease), box-shadow .25s var(--ease), transform .25s var(--ease);
}
.onboard-path::before {
  content: '';
  position: absolute;
  top: 0; left: 0; right: 0; height: 35%;
  background: linear-gradient(to bottom, rgba(255,255,255,0.05) 0%, rgba(255,255,255,0) 100%);
  pointer-events: none;
  border-radius: 4px 4px 0 0;
}
.onboard-path:hover {
  border-color: var(--accent-ink);
  box-shadow: 0 8px 24px rgba(0,0,0,0.5);
  transform: translateY(-2px);
}
.onboard-path.on {
  border-color: var(--accent);
  background: linear-gradient(135deg, rgba(80,50,0,0.6) 0%, rgba(40,25,0,0.5) 100%);
  box-shadow: 0 10px 28px rgba(0,0,0,0.45), inset 0 1px 0 rgba(255,255,255,0.04);
}

/* ── Scanner progress bar ─────────────────────────────────────────────────
   App renders the scan progress inline; .scanner-progress-bar /
   .scanner-progress-fill re-use the mockup names exactly.
   ─────────────────────────────────────────────────────────────────────── */

.scanner-progress-bar {
  height: 8px;
  background: rgba(0,0,0,0.4);
  border-radius: 6px;
  overflow: hidden;
  margin: 12px 0;
  box-shadow: inset 0 1.5px 3px rgba(0,0,0,0.3);
  border: 1px solid var(--line);
}
.scanner-progress-fill {
  height: 100%;
  background: linear-gradient(90deg, var(--warning-color) 0%, var(--accent) 60%, var(--good) 100%);
  border-radius: 6px;
  box-shadow: 0 0 8px rgba(202,138,4,0.3);
  transition: width 0.3s ease-out;
  position: relative;
}
.scanner-progress-fill::after {
  content: '';
  position: absolute;
  top: 0; left: 0; right: 0;
  height: 40%;
  background: rgba(255,255,255,0.35);
}

/* ── Scan log panel ───────────────────────────────────────────────────────
   App renders scan logs as a scrolling text area; we give it the terminal
   slot look.
   ─────────────────────────────────────────────────────────────────────── */

.scan-logs {
  font-family: "Courier Prime", ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 12px;
  color: var(--ink);
  max-height: 180px;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 4px;
  margin-top: 14px;
  padding: 14px;
  background: rgba(0,0,0,0.35);
  border: 2px solid var(--line);
  border-top-color: #0b0a0a;
  border-left-color: #0b0a0a;
  border-radius: 4px;
  box-shadow: inset 0 2px 6px rgba(0,0,0,0.7);
}

/* ── Status / severity badges ─────────────────────────────────────────────
   The onboard-status badges (clean / pending) in project cards.
   ─────────────────────────────────────────────────────────────────────── */

.pg-onboard-badge {
  font-family: "Courier Prime", ui-monospace, monospace;
  font-weight: 700;
  box-shadow: 1px 1px 3px rgba(0,0,0,0.5);
}

/* ── Re-emit local button (issue #106) ────────────────────────────────────
   A dedicated button class for the "Re-emit rules locally" action: amber
   primary that reads as a sibling to .btn-run but at a slightly smaller
   size so it fits beside the PR-emit button without competing.
   ─────────────────────────────────────────────────────────────────────── */

.btn-emit-local {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  font: inherit;
  font-size: 13px;
  font-weight: 700;
  color: #fff;
  background: linear-gradient(180deg, var(--accent) 0%, var(--accent-ink) 100%);
  border: 2px solid var(--accent-ink);
  border-top-color: var(--accent);
  border-bottom-color: #7a5200;
  border-radius: 7px;
  padding: 9px 16px;
  cursor: pointer;
  text-shadow: 0 1px 2px rgba(0,0,0,0.5);
  box-shadow: 0 3px 8px rgba(0,0,0,0.45), inset 0 1px 0 rgba(255,255,255,0.12);
  transition: background .2s var(--ease), box-shadow .2s var(--ease), transform .15s var(--ease);
  position: relative;
  overflow: hidden;
}
.btn-emit-local::after {
  content: '';
  position: absolute;
  top: 1px; left: 1px; right: 1px;
  height: 35%;
  background: linear-gradient(to bottom, rgba(255,255,255,0.10) 0%, rgba(255,255,255,0) 100%);
  border-radius: 5px 5px 0 0;
  pointer-events: none;
}
.btn-emit-local:hover:not(:disabled) {
  background: linear-gradient(180deg, #dba012 0%, var(--accent-ink) 100%);
  box-shadow: 0 5px 14px rgba(0,0,0,0.55), inset 0 1px 0 rgba(255,255,255,0.14);
  transform: translateY(-1px);
}
.btn-emit-local:active:not(:disabled) {
  background: linear-gradient(180deg, #a16207 0%, #7a5200 100%);
  transform: translateY(1px);
  box-shadow: 0 1px 3px rgba(0,0,0,0.4), inset 0 2px 5px rgba(0,0,0,0.5);
}
.btn-emit-local:disabled {
  opacity: 0.45;
  cursor: not-allowed;
  transform: none;
  box-shadow: none;
}

/* ══════════════════════════════════════════════════════════════════════════════
   SURFACE 1 — 3-phase UoW nav-rail tabs
   Mockup: .phase-navigator-rail / .phase-nav-tab / .active / .finished /
           .phase-nav-name / .phase-status-indicator / .phase-nav-desc
   App:    .uow-phase-topbar (the row that holds status + tabs + stop)
           .uow-phase-tabs  (the flex container for the three tab buttons)
           .uow-phase-tab   (each button; + .active + .finished modifiers)
   ══════════════════════════════════════════════════════════════════════════════ */

/* Topbar row that holds the status pill, phase tabs, and optional stop button */
.uow-phase-topbar {
  display: flex;
  align-items: center;
  gap: 12px;
  flex-wrap: wrap;
  padding: 12px 16px;
  border-bottom: 1.5px solid var(--line);
  background: rgba(26,24,22, var(--opacity-mid));
}

/* Status "Status: <value>" inline pair */
.uow-phase-status {
  display: flex;
  align-items: center;
  gap: 6px;
  white-space: nowrap;
}
.uow-status-label {
  font-size: 11px;
  font-weight: 700;
  letter-spacing: .05em;
  text-transform: uppercase;
  color: var(--ink-faint);
}
.uow-status-badge {
  font-size: 11.5px;
  font-weight: 600;
  color: var(--ink-soft);
  background: rgba(255,255,255,0.07);
  border: 1px solid rgba(255,255,255,0.12);
  border-radius: 999px;
  padding: 2px 9px;
}

/* The three-tab flex band */
.uow-phase-tabs {
  display: flex;
  gap: 8px;
  flex: 1;
  min-width: 0;
}

/* Individual phase tab */
.uow-phase-tab {
  flex: 1;
  padding: 10px 14px;
  border-radius: var(--r-sm);
  border: 1.5px solid rgba(255,255,255,0.08);
  background: rgba(0,0,0,0.22);
  cursor: pointer;
  font-size: 13px;
  font-weight: 700;
  font-family: "Courier Prime", ui-monospace, monospace;
  color: var(--ink-soft);
  letter-spacing: 0.02em;
  text-align: left;
  position: relative;
  transition: all 0.25s var(--ease);
  box-shadow: 0 2px 6px rgba(0,0,0,0.18), inset 0 1px 0 rgba(255,255,255,0.04);
  /* Sheen */
  background-image: linear-gradient(to bottom, rgba(255,255,255,0.04) 0%, rgba(255,255,255,0) 50%);
}

.uow-phase-tab:hover {
  background: rgba(26,24,22,0.5);
  border-color: rgba(202,138,4,0.4);
  color: var(--ink);
  transform: translateY(-1px);
}

/* Active (currently selected) tab */
.uow-phase-tab.active {
  background: rgba(40,32,0,0.65);
  border-color: var(--accent);
  color: var(--ink);
  box-shadow: 0 6px 18px rgba(0,0,0,0.35), inset 0 1px 0 rgba(255,255,255,0.06);
}

/* Amber gradient underline on active tab — the key visual signal */
.uow-phase-tab.active::after {
  content: '';
  position: absolute;
  bottom: 0;
  left: 15%;
  width: 70%;
  height: 3px;
  background: linear-gradient(90deg, var(--warning-color), var(--accent));
  border-radius: 99px;
  box-shadow: 0 0 6px rgba(202,138,4,0.55);
}

/* Finished tab (phase done) */
.uow-phase-tab.finished {
  border-color: rgba(22,163,74,0.4);
  background: rgba(22,163,74,0.08);
  color: var(--ink-soft);
}

.uow-phase-tab.finished::before {
  content: '✓ ';
  color: var(--good);
  font-weight: 700;
}

/* Status indicator dot (sits before the phase name via inline rendering) */
.uow-phase-status-dot {
  display: inline-block;
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: rgba(200,190,180,0.5);
  margin-right: 7px;
  vertical-align: middle;
  box-shadow: inset 0 1px 1px rgba(0,0,0,0.2);
}
.uow-phase-tab.active .uow-phase-status-dot {
  background: var(--accent);
  box-shadow: 0 0 5px rgba(202,138,4,0.7);
}
.uow-phase-tab.finished .uow-phase-status-dot {
  background: var(--good);
  box-shadow: 0 0 5px rgba(22,163,74,0.6);
}


/* ══════════════════════════════════════════════════════════════════════════════
   SURFACE 2 — Chat + clarification cards (Bletchley amber, legible foreground)
   Mockup: .dialog-card / .dialog-header / .dialog-opt-btn / .dialog-opt-btn.selected
   App:    .clarify-q-card / .clarify-q-question / .clarify-q-option / .on
           .uow-agent-chat-turn (+ .user / .ai role classes applied inline)
           .uow-agent-chat-text
           .chat-panel / .chat-head / .chat-log / .chat-turn / .chat-turn-text
   Readability adjustment: amber border-left accent, NOT amber backgrounds on text
   — foreground always uses --ink / --ink-soft so it stays legible on dark ground.
   ══════════════════════════════════════════════════════════════════════════════ */

/* Clarification question card: amber left accent + warm dark surface */
.clarify-q-card {
  border: 1.5px solid rgba(202,138,4,0.35);
  border-left: 4px solid var(--accent);
  background: rgba(26,24,22, var(--opacity-high));
  border-radius: var(--r-sm);
  box-shadow: 0 4px 14px rgba(0,0,0,0.35), inset 0 1px 0 rgba(255,255,255,0.04);
}

/* Question text inside the clarify card */
.clarify-q-question {
  color: var(--ink);
  font-weight: 700;
  font-size: 13.5px;
}

/* Addressee label below the question */
.clarify-q-addressee {
  color: var(--accent-ink);
}

/* Option buttons within the clarify card */
.clarify-q-option {
  border: 1.5px solid rgba(255,255,255,0.10);
  background: rgba(0,0,0,0.22);
  border-radius: var(--r-sm);
  padding: 9px 11px;
  transition: all 0.22s var(--ease);
  position: relative;
  overflow: hidden;
}
/* Subtle sheen */
.clarify-q-option::before {
  content: '';
  position: absolute;
  top: 0; left: 0; right: 0; height: 35%;
  background: linear-gradient(to bottom, rgba(255,255,255,0.05) 0%, rgba(255,255,255,0) 100%);
  pointer-events: none;
}
.clarify-q-option:hover {
  border-color: rgba(202,138,4,0.5);
  background: rgba(26,24,22,0.5);
  transform: translateX(2px);
  box-shadow: 0 3px 10px rgba(0,0,0,0.28);
}
/* Selected option: amber accent border + warm amber wash — text stays --ink for contrast */
.clarify-q-option.on {
  background: linear-gradient(135deg, rgba(60,40,0,0.65) 0%, rgba(30,20,0,0.55) 100%);
  border-color: var(--accent);
  box-shadow: 0 4px 12px rgba(0,0,0,0.35), inset 0 1px 0 rgba(255,255,255,0.05);
}
/* Option label text: keep full contrast */
.clarify-q-option-label {
  color: var(--ink);
  font-weight: 600;
}
.clarify-q-option-desc {
  color: var(--ink-soft);
}

/* Agent chat turns inside the UoW phase body */
.uow-agent-chat-turn {
  padding: 8px 11px;
  border-radius: 10px;
  background: rgba(26,24,22, var(--opacity-high));
  border: 1px solid var(--line);
}
/* "you" role: amber-washed bubble, text stays dark-on-amber-wash for contrast */
.uow-agent-chat-turn.user {
  align-self: flex-end;
  background: var(--accent-wash);
  border-color: rgba(202,138,4,0.3);
}
/* "ai" / engine role: standard dark surface, amber-left accent */
.uow-agent-chat-turn.ai {
  align-self: flex-start;
  border-left: 3px solid var(--accent);
  border-radius: 0 10px 10px 0;
}
/* Chat role label */
.uow-agent-chat-role {
  font-size: 10px;
  font-weight: 700;
  letter-spacing: .06em;
  text-transform: uppercase;
  color: var(--accent-ink);
  display: block;
  margin-bottom: 4px;
}
/* Chat body text: always high-contrast --ink */
.uow-agent-chat-text {
  color: var(--ink);
  font-size: 13px;
  line-height: 1.5;
}

/* The research chat panel FAB window: amber border top + darker surface */
.chat-panel {
  border-color: var(--line);
  background: rgba(26,24,22, var(--opacity-high));
}

/* Chat header bar */
.chat-head {
  background: rgba(20,18,17,0.97);
  border-bottom: 1.5px solid var(--line);
}

/* Chat title in header */
.chat-title {
  color: var(--ink);
  font-family: "Courier Prime", ui-monospace, monospace;
  font-weight: 700;
}

/* Chat log area: same dark surface */
.chat-log {
  background: rgba(22,20,18, var(--opacity-low));
}

/* AI (engine) chat turn text: amber left border, dark bg, high-contrast --ink text */
.chat-turn.ai .chat-turn-text {
  background: rgba(26,24,22,0.92);
  border: 1px solid var(--line);
  border-left: 3px solid var(--accent);
  border-radius: 0 10px 10px 0;
  color: var(--ink);      /* legible warm-white on near-black */
}
/* User chat turn text: amber wash, muted amber border — keep text color at --ink */
.chat-turn.you .chat-turn-text {
  background: var(--accent-wash);
  border-color: rgba(202,138,4,0.28);
  color: var(--ink);      /* NOT amber text on amber wash — too low contrast */
}

/* Chat compose row */
.chat-compose {
  background: rgba(20,18,17,0.97);
  border-top: 1.5px solid var(--line);
}


/* ══════════════════════════════════════════════════════════════════════════════
   SURFACE 3 — Table chrome (.chorale-root container + scan/rules page wrappers)
   Mockup: .table-container — glass bg, 1.5px glass border, 6px radius, shadow
   App:    .chorale-root (chorale's own root wrapper on every table)
           .scan-results (the findings-table page section in the scan view)
           .routine-table (the routines table)
   We ONLY style the app-level container/chrome; chorale internals are left alone
   (they inherit the --chorale-* palette vars already set in :root).
   ══════════════════════════════════════════════════════════════════════════════ */

/* Chorale table outer chrome: glass card matching mockup .table-container */
.chorale-root {
  background: rgba(26,24,22, var(--opacity-high));
  border: 1.5px solid var(--line);
  border-radius: var(--r-sm);
  overflow: hidden;
  margin-top: 16px;
  box-shadow:
    0 15px 40px rgba(0,0,0,0.65),
    inset 0 1px 0 rgba(255,255,255,0.04),
    inset 0 -1px 3px rgba(0,0,0,0.35);
  position: relative;
}

/* ── Chorale Theme::Dark transparency override ──────────────────────────────
   Chorale injects its own <style> with .chorale-root[data-chorale-theme="dark"]
   AFTER our stylesheet, resetting --chorale-surface to opaque #1e1e1e and
   --chorale-header-bg to opaque #252526.  We fight back with !important so the
   bombe peeks through the table surface and header while cells stay readable.
   Inline styles reference var(--chorale-surface) / var(--chorale-header-bg), so
   overriding the vars here propagates to every cell/header automatically.
   Do NOT make popovers/inputs translucent (they have their own vars and must
   stay opaque for readability). ────────────────────────────────────────────── */
.chorale-root[data-chorale-theme="dark"] {
  --chorale-surface:    rgba(22,19,15,0.78) !important;   /* table body + frozen cells */
  --chorale-header-bg:  rgba(16,13,11,0.88) !important;   /* column headers + filter row */
  --chorale-toolbar-bg: rgba(16,13,11,0.88) !important;   /* pagination / export toolbar */
  --chorale-row-bg:     rgba(22,19,15,0.60) !important;   /* explicit row bg (light theme only, but set for parity) */
}

/* Amber accent line at the top of each table chrome, matching the topbar cable motif */
.chorale-root::before {
  content: '';
  position: absolute;
  top: 0; left: 0; right: 0; height: 2px;
  background: linear-gradient(90deg, transparent, var(--accent), transparent);
  opacity: 0.55;
  pointer-events: none;
  z-index: 1;
}

/* Scan results section wrapper: breathe around the table + own background */
.scan-results {
  background: transparent;
  border-radius: var(--r-sm);
}

/* Routines table chrome: same glass treatment */
.routine-table {
  background: rgba(26,24,22, var(--opacity-high));
  border: 1.5px solid var(--line);
  border-radius: var(--r-sm);
  overflow: hidden;
  box-shadow:
    0 10px 28px rgba(0,0,0,0.55),
    inset 0 1px 0 rgba(255,255,255,0.04);
}

/* Routine table header row: darker band matching mockup .chorale-thead */
.routine-head {
  background: rgba(20,18,17,0.92);
  border-bottom: 1.5px solid var(--line);
  color: var(--ink);
}

/* Routine table body rows: subtle warm ground, amber hover */
.routine-row:not(.routine-head) {
  background: transparent;
  transition: background 0.18s var(--ease);
}
.routine-row:not(.routine-head):hover {
  background: rgba(202,138,4,0.05);
}

/* ── Credentials panel ──────────────────────────────────────────────────────── */

.credentials-panel {
  padding: 24px 28px;
  max-width: 660px;
  display: flex;
  flex-direction: column;
  gap: 24px;
  overflow-y: auto;
  overflow-x: hidden;   /* overflow-y:auto implicitly makes x:auto; force-hide the h-scrollbar */
}
.credentials-title {
  margin: 0;
  font-size: 20px;
  font-weight: 600;
  color: var(--ink);
}
.credentials-intro {
  margin: 0;
  font-size: 13px;
  color: var(--ink-soft);
  line-height: 1.5;
}
.credentials-field-section {
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: var(--r-md);
  padding: 16px 20px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.credentials-field-header {
  display: flex;
  align-items: center;
  gap: 10px;
}
.credentials-label {
  font-size: 14px;
  font-weight: 600;
  color: var(--ink);
}
.credentials-badge-set {
  font-size: 11px;
  font-weight: 600;
  background: rgba(22,163,74,0.18);
  color: var(--good);
  border-radius: var(--r-sm);
  padding: 2px 7px;
  letter-spacing: 0.03em;
}
.credentials-badge-unset {
  font-size: 11px;
  font-weight: 500;
  background: var(--line-soft);
  color: var(--ink-faint);
  border-radius: var(--r-sm);
  padding: 2px 7px;
}
.credentials-hint {
  margin: 0;
  font-size: 12px;
  color: var(--ink-soft);
  line-height: 1.5;
}
.credentials-masked {
  margin: 0;
  font-size: 12px;
  font-family: ui-monospace, "SFMono-Regular", Consolas, monospace;
  color: var(--ink-soft);
  background: var(--accent-wash);
  border-radius: var(--r-sm);
  padding: 3px 8px;
  display: inline-block;
}
.credentials-input-row {
  display: flex;
  gap: 10px;
  align-items: center;
}
.credentials-input {
  flex: 1;
  background: rgba(255,255,255,0.04);
  border: 1px solid var(--line);
  border-radius: var(--r-sm);
  color: var(--ink);
  font-size: 13px;
  padding: 7px 10px;
  transition: border-color 0.15s var(--ease), box-shadow 0.15s var(--ease);
}
.credentials-input:focus {
  outline: none;
  border-color: var(--accent);
  box-shadow: 0 0 0 2px var(--accent-wash);
}
.credentials-save-btn {
  flex-shrink: 0;
}
.credentials-remove-btn {
  flex-shrink: 0;
  background: transparent;
  border: 1px solid var(--line);
  color: inherit;
  border-radius: 6px;
  padding: 6px 12px;
  cursor: pointer;
}

/* ── Bombe animation settings (inside the Settings panel) ── */
.bombe-settings-section {
  margin-top: 28px;
  padding-top: 24px;
  border-top: 1px solid var(--line);
}
.bombe-settings-hint {
  font-size: 13px;
  color: var(--ink-faint);
  margin: 4px 0 14px;
  line-height: 1.5;
}
.bombe-settings-row {
  display: flex;
  gap: 20px;
  align-items: center;
  flex-wrap: wrap;
}
.bombe-settings-item {
  display: flex;
  align-items: center;
  gap: 10px;
}
.bombe-settings-item-label {
  font-size: 14px;
  color: var(--ink-soft);
  font-weight: 500;
  min-width: 52px;
}
/* ON/OFF toggle button */
/* Model backend CLI ⟷ API segmented control */
.backend-toggle {
  display: inline-flex;
  gap: 0;
  border: 1.5px solid var(--line);
  border-radius: 999px;
  overflow: hidden;
  margin-top: 4px;
}
.backend-seg {
  font: inherit;
  font-size: 13px;
  font-weight: 700;
  letter-spacing: .05em;
  padding: 6px 22px;
  border: none;
  background: var(--paper);
  color: var(--ink-soft);
  cursor: pointer;
  transition: background 0.2s ease, color 0.2s ease;
}
.backend-seg:hover:not(.backend-seg-active) {
  color: var(--accent-ink);
}
.backend-seg-active {
  background: var(--accent);
  color: #fff;
  cursor: default;
}
.backend-toggle-locked { opacity: 0.5; border-style: dashed; }
.backend-toggle-locked .backend-seg { cursor: not-allowed; }
.backend-key-warning {
  margin-top: 8px;
  font-size: 13px;
}

/* ── Data safety (OpenRouter provider-safety toggle, Pass 2 §3) ── */
/* Reuses .backend-toggle / .backend-seg (the CLI ⟷ API segmented control) via
   .safety-toggle; only the active/OFF ("testing mode") segment needs its own
   danger-red styling so it reads as visibly different from a normal selection. */
.backend-seg-danger {
  background: var(--danger-color, #dc2626) !important;
}
.safety-confirm-dialog {
  margin-top: 10px;
  padding: 12px 14px;
  border: 1.5px solid var(--danger-color, #dc2626);
  border-radius: var(--r-md);
  background: rgba(220,38,38,0.08);
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.safety-confirm-text {
  margin: 0;
  font-size: 13px;
  color: var(--ink);
  line-height: 1.5;
  font-weight: 600;
}
.safety-confirm-actions {
  display: flex;
  gap: 10px;
  justify-content: flex-end;
}

/* ── Provider picker (Pass 2 §5) ── */
.provider-picker {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-top: 6px;
  flex-wrap: wrap;
}
.provider-picker-label {
  font-size: 12px;
  font-weight: 600;
  color: var(--ink-soft);
}
.provider-picker-select {
  background: rgba(255,255,255,0.04);
  border: 1px solid var(--line);
  border-radius: var(--r-sm);
  color: var(--ink);
  font-size: 12px;
  padding: 4px 8px;
  max-width: 100%;
}
.provider-picker-status {
  font-size: 12px;
}
.bombe-toggle-btn {
  font: inherit;
  font-size: 13px;
  font-weight: 700;
  letter-spacing: .05em;
  border-radius: 999px;
  padding: 6px 18px;
  border: 1.5px solid;
  cursor: pointer;
  transition: background 0.22s ease, color 0.22s ease, border-color 0.22s ease, box-shadow 0.22s ease;
}
.bombe-toggle-btn-on {
  background: var(--accent);
  color: #fff;
  border-color: var(--accent);
  box-shadow: 0 2px 8px rgba(202,138,4,0.30);
}
.bombe-toggle-btn-on:hover {
  background: var(--accent-ink);
  border-color: var(--accent-ink);
}
.bombe-toggle-btn-off {
  background: var(--paper);
  color: var(--ink-soft);
  border-color: var(--line);
}
.bombe-toggle-btn-off:hover {
  border-color: var(--accent);
  color: var(--accent-ink);
}
/* Play/Pause preview button */
.bombe-preview-btn {
  font: inherit;
  font-size: 13px;
  font-weight: 600;
  border-radius: 999px;
  padding: 6px 18px;
  border: 1.5px solid var(--line);
  background: var(--surface);
  color: var(--ink-soft);
  cursor: pointer;
  transition: background 0.22s ease, color 0.22s ease, border-color 0.22s ease;
}
.bombe-preview-btn:hover:not(:disabled) {
  border-color: var(--accent);
  color: var(--accent-ink);
}
.bombe-preview-btn-active {
  background: var(--accent-wash);
  border-color: var(--accent);
  color: var(--accent-ink);
}
.bombe-preview-btn:disabled {
  opacity: 0.4;
  cursor: not-allowed;
}

/* ---- Saved inspections ---------------------------------------------------- */
.history-controls { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; margin-bottom: 8px; }
/* Wide enough for its whole hint ("Search by repository, state or date"), whatever the window. */
.history-search { flex: 1 1 320px; min-width: min(320px, 100%); max-width: 420px; box-sizing: border-box; }

/* ---- Design canvas (2026-07-01) ------------------------------------------ */
/* It takes the focus when a console opens, as the page and not as a control. */
.cockpit-scroll:focus { outline: none; }
.cockpit-scroll-full { display: flex; flex-direction: column; overflow: hidden; flex: 1; }
.design-canvas { display: flex; height: 100%; overflow: hidden; }
.design-tree-pane { width: 280px; min-width: 200px; border-right: 1px solid var(--line); display: flex; flex-direction: column; overflow-y: auto; }
.design-tree-head { padding: 14px 14px 8px; border-bottom: 1px solid var(--line-soft); }
.design-root-id { font-size: 10.5px; font-family: ui-monospace, monospace; color: var(--ink-faint); margin: 4px 0 0; word-break: break-all; }
.design-tree-empty { padding: 14px; display: flex; flex-direction: column; gap: 14px; }
.design-new-root { display: flex; flex-direction: column; gap: 6px; }
.design-input-label { font-size: 11px; font-weight: 700; text-transform: uppercase; letter-spacing: .06em; color: var(--ink-faint); margin: 0; }
.design-input { width: 100%; padding: 6px 8px; border: 1px solid var(--line); border-radius: 6px; background: var(--paper); color: var(--ink); font-size: 13px; box-sizing: border-box; }
.design-node-list { flex: 1; overflow-y: auto; }
.design-node-row { display: flex; align-items: center; gap: 6px; padding: 8px 12px; border-bottom: 1px solid var(--line-soft); cursor: pointer; min-width: 0; }
.design-node-row:hover { background: var(--paper-raise); }
.design-node-row.selected { background: rgba(59,130,246,0.10); border-left: 3px solid var(--accent); }
.design-node-type { font-size: 10px; font-weight: 700; padding: 2px 5px; border-radius: 4px; background: var(--paper-raise); color: var(--ink-soft); text-transform: uppercase; letter-spacing: .05em; flex-shrink: 0; }
.design-node-type.lg { font-size: 12px; padding: 3px 8px; }
.design-node-title { flex: 1; font-size: 12.5px; color: var(--ink); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.design-node-del { background: none; border: none; cursor: pointer; color: var(--ink-faint); font-size: 16px; line-height: 1; padding: 0 2px; flex-shrink: 0; }
.design-node-del:hover { color: var(--bad); }
.design-add-child { padding: 8px 12px; border-top: 1px solid var(--line-soft); }
.design-reset-btn { width: 100%; padding: 10px; background: none; border: none; border-top: 1px solid var(--line); cursor: pointer; font-size: 12.5px; color: var(--ink-soft); text-align: left; }
.design-reset-btn:hover { background: var(--paper-raise); }
.design-author-pane { flex: 1; overflow-y: auto; padding: 20px 24px 88px; }
.design-author-empty { display: flex; align-items: center; justify-content: center; height: 100%; }
.design-node-panel { display: flex; flex-direction: column; gap: 16px; max-width: 760px; }
.design-node-panel-head { display: flex; flex-direction: column; gap: 4px; }
.design-node-panel-title { font-size: 18px; font-weight: 700; color: var(--ink); margin: 4px 0 0; }
.design-node-id { font-size: 10.5px; font-family: ui-monospace, monospace; color: var(--ink-faint); margin: 0; }
.design-draft-body { padding: 12px 14px; border: 1px solid var(--line); border-radius: 8px; background: var(--surface); font-size: 13.5px; line-height: 1.6; }
.design-chat { max-height: 320px; }
.design-send-row { display: flex; gap: 10px; align-items: flex-end; }
.design-input-area { flex: 1; padding: 8px 10px; border: 1px solid var(--line); border-radius: 8px; background: var(--paper); color: var(--ink); font-size: 13.5px; resize: vertical; min-height: 72px; font-family: inherit; }
.design-proposed-section { display: flex; flex-direction: column; gap: 8px; }
.design-proposed { display: flex; flex-direction: column; gap: 10px; }
.design-proposed-chip { font-size: 12.5px; padding: 4px 12px; border-radius: 16px; border: 1px solid rgba(59,130,246,0.35); color: #60a5fa; background: rgba(59,130,246,0.08); }
.design-proposed-item { padding: 10px 14px; border-radius: 8px; border: 1px solid rgba(59,130,246,0.35); background: rgba(59,130,246,0.06); }
.design-proposed-title { font-size: 13px; font-weight: 600; color: #60a5fa; margin: 0 0 6px 0; }
.design-proposed-body { font-size: 12.5px; color: var(--ink-soft); line-height: 1.6; }
.design-publish-section { display: flex; flex-direction: column; gap: 8px; padding-top: 16px; border-top: 1px solid var(--line-soft); }
.design-publish-row { display: flex; gap: 10px; align-items: center; }

/* ── Saved-designs list (per-project designs persistence) ─────────────────────
 * Shown in the tree pane's empty state: each saved design is a clickable row with a
 * status badge, a "Type · N nodes" meta line, a trimmed updated date, and a two-step
 * inline delete. Mirrors the design-node-row rhythm; badges reuse the spine-badge scale. */
.design-saved { display: flex; flex-direction: column; gap: 4px; }
.design-saved-row { display: flex; align-items: center; gap: 8px; padding: 10px 10px; border: 1px solid var(--line-soft); border-radius: 8px; background: var(--paper); cursor: pointer; min-width: 0; }
.design-saved-row:hover { background: var(--paper-raise); border-color: var(--line); }
.design-saved-main { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 4px; }
.design-saved-titlerow { display: flex; align-items: center; gap: 6px; min-width: 0; }
.design-saved-title { font-size: 13px; font-weight: 700; color: var(--ink); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.design-saved-meta { display: flex; align-items: center; gap: 8px; }
.design-saved-metatext { font-size: 11px; color: var(--ink-soft); }
.design-saved-updated { font-size: 10.5px; color: var(--ink-faint); }
.design-saved-del { background: none; border: none; cursor: pointer; color: var(--ink-faint); font-size: 13px; line-height: 1; padding: 2px 4px; flex-shrink: 0; border-radius: 5px; }
.design-saved-del:hover { color: var(--bad); background: var(--paper-raise); }
.design-saved-confirm { flex-shrink: 0; font-size: 11px; font-weight: 700; padding: 4px 8px; border-radius: 6px; border: 1px solid var(--bad); background: rgba(176,67,46,0.12); color: var(--bad); cursor: pointer; }
.design-saved-confirm:hover { background: rgba(176,67,46,0.20); }
.design-load-advanced { padding-top: 12px; border-top: 1px solid var(--line-soft); }

/* Status badge — draft = neutral/muted-accent, published = green, archived = muted gray.
 * Same pill geometry as spine-badge; colors track the badge design tokens. */
.design-status-badge { font-size: 9.5px; font-weight: 700; letter-spacing: .05em; text-transform: uppercase; padding: 2px 7px; border-radius: 999px; white-space: nowrap; flex-shrink: 0; }
.design-status-badge.draft { background: rgba(47,95,158,0.18); color: #7ca8e0; }
.design-status-badge.published { background: rgba(22,163,74,0.18); color: #4ade80; }
.design-status-badge.archived { background: rgba(140,128,117,0.18); color: var(--ink-faint); }

/* Open-design header: status badge + auto-save indicator + archive toggle. */
.design-head-status { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; margin-top: 8px; }
.design-autosave { font-size: 10.5px; font-weight: 600; color: #4ade80; letter-spacing: .02em; }
.design-archive-btn { font-size: 11px; font-weight: 600; padding: 3px 9px; border-radius: 6px; border: 1px solid var(--line); background: var(--paper); color: var(--ink-soft); cursor: pointer; }
.design-archive-btn:hover:not(:disabled) { background: var(--paper-raise); color: var(--ink); border-color: var(--ink-faint); }
.design-archive-btn:disabled { opacity: .5; cursor: default; }
.mockup-panel { margin-top: 20px; border: 1px solid var(--line); border-radius: 10px; overflow: hidden; }
.mockup-toggle { width: 100%; padding: 10px 14px; background: var(--surface); border: none; cursor: pointer; font-size: 13px; font-weight: 600; color: var(--ink-soft); text-align: left; }
.mockup-toggle:hover { background: var(--paper-raise); color: var(--ink); }
.mockup-body { display: flex; height: 480px; border-top: 1px solid var(--line); }
.mockup-left { width: 280px; min-width: 220px; border-right: 1px solid var(--line); padding: 14px; display: flex; flex-direction: column; gap: 10px; overflow-y: auto; }
.mockup-actions { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
.mockup-right { flex: 1; display: flex; flex-direction: column; background: var(--paper); }
.mockup-iframe { width: 100%; height: 100%; border: none; display: block; }
.mockup-placeholder { display: flex; align-items: center; justify-content: center; height: 100%; }

/* ═══════════════════════════════════════════════════════════════════════════
   UI-polish pass: previously-undefined class families (whole panels referenced
   in rsx! with no CSS at all) + systemic margin-footgun + alignment fixes.
   Grouped by area; SOC-2 (soc2-*) is explicitly untouched (deferred for MVP).
   ═══════════════════════════════════════════════════════════════════════════ */

/* ── Part 3: margin-footgun per-container fixes (base .btn-run/.btn-restart keep
   their standalone margins; these containers zero them so buttons align with
   the controls beside them, same pattern as the existing .findings-toolbar fix). ── */
.rules-emit .btn-run { margin-bottom: 0; }
.triage-process .btn-run { margin-bottom: 0; }
.drift-update-btn { margin-bottom: 0; }
.soft-ctx-card .btn-run { margin-bottom: 0; }
/* Covers the three .tier-map-editor-based Save buttons (fleet model bands, stall
   thresholds, L3 review) — each renders its Save button as a direct child. */
.tier-map-editor > .btn-run { align-self: flex-start; margin-bottom: 0; }
.findings-toolbar .btn-restart { margin-right: 0; }
.proj-bar .btn-restart { margin-right: 0; }
.uow-review-ask { margin-right: 0; }

/* ── C1: stall-thresholds + L3-review model rows misuse the 3-col .tier-map-row
   grid (90px label column truncates their longer labels). ── */
.stall-thresholds-editor .tier-map-row, .l3-review-model-row {
  grid-template-columns: 200px 1fr;
}
/* ── C2: the L3-review toggle row should read as a flex toggle (mirrors
   .vision-toggle-row), not inherit .tier-map-row's grid. ── */
.l3-review-toggle-row { display: flex; align-items: center; gap: 10px; }
.l3-review-checkbox { width: 15px; height: 15px; cursor: pointer; accent-color: var(--accent); }
.l3-review-toggle-hint { font-size: 13px; color: var(--ink); }

/* ── C7: audit-model-row is redefined above (Audit model picker section) to a
   170px/1fr grid so all 7 audit-option rows share one label column. ── */

/* ── C11: rule-modal Sources block — replace inline light-theme hex colors with
   theme-token classes. ── */
.rule-modal-source-row { margin: 4px 0 8px; }
.rule-modal-source-link { color: var(--accent-ink); text-decoration: underline; word-break: break-all; }
.rule-modal-source-linter { color: var(--ink-soft); margin-left: 6px; }
.rule-modal-source-url { color: var(--ink-faint); font-size: 0.85em; word-break: break-all; }

/* ── Part 2: UoW decision row + cards (uow.rs DecisionsReviewPanel) ── */
.uow-decisions-review { display: flex; flex-direction: column; gap: 12px; }
.uow-investigation-empty {
  border: 1px solid rgba(202,138,4,0.35); background: rgba(202,138,4,0.08);
  border-radius: 10px; padding: 11px 12px;
}
.uow-investigation-empty-h { font-size: 13px; font-weight: 700; color: var(--ink); margin: 0 0 4px; }
.uow-investigation-note {
  border: 1px solid var(--line); background: var(--surface); border-radius: 10px;
  padding: 11px 12px; display: flex; flex-direction: column; gap: 8px;
}
.uow-investigation-note-head { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
.uow-decisions { display: flex; flex-direction: column; gap: 8px; }
.uow-decision-card {
  border: 1px solid var(--line); background: var(--surface); border-radius: 9px;
  padding: 10px 12px; display: flex; flex-direction: column; gap: 5px;
}
.uow-decision-head { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
.uow-decision-label { font-size: 13px; font-weight: 700; color: var(--ink); }
.uow-decision-q { font-size: 12.5px; color: var(--ink-soft); margin: 0; line-height: 1.4; }
.uow-decision-rationale { font-size: 12.5px; color: var(--ink); margin: 0; line-height: 1.4; }
.uow-decision-reject-reason { font-size: 12px; color: #f87171; margin: 0; }
.uow-decision-actions { display: flex; gap: 8px; margin-top: 2px; }
.uow-decision-add { display: flex; flex-direction: column; gap: 8px; margin-top: 6px; }
.uow-decision-input {
  width: 100%; box-sizing: border-box; border: 1px solid var(--line); border-radius: 8px;
  padding: 7px 10px; font-size: 12.5px; color: var(--ink); background: #11100f; font-family: inherit;
}
textarea.uow-decision-input { resize: vertical; min-height: 60px; }
.uow-decision-add .btn-run { align-self: flex-start; margin-bottom: 0; }
.uow-decisions-ready { font-size: 12.5px; color: #4ade80; font-weight: 600; margin: 4px 0 0; }

/* ── Part 2: agent chat composers (uow.rs investigation + development scopes) ──
   Mirrors the .authoring-input-row pattern. The turn classes (.uow-agent-chat-turn/
   -text) already exist; this is only the container + input row. ── */
.uow-agent-chat { display: flex; flex-direction: column; gap: 10px; margin-top: 12px; }
.uow-agent-chat-input-row { display: flex; gap: 10px; align-items: flex-end; }
.uow-agent-chat-input-row textarea {
  flex: 1; min-width: 0; resize: vertical; min-height: 64px;
}
.uow-agent-chat-input-row .btn-run { margin-bottom: 0; flex: none; }

/* ── Part 2: run provenance + sign-off (live_run.rs RunProvenancePanel) ──
   A distinct (but visually-consistent) family from .uow-provenance*/.uow-signoff-row —
   this panel shows the fuller allow/deny/bounce tally breakdown. ── */
.run-provenance { margin-top: 14px; border-top: 1px solid var(--line); padding-top: 12px; }
.run-provenance-h { font-size: 10px; font-weight: 800; letter-spacing: .07em; text-transform: uppercase; color: var(--ink-faint); margin: 0 0 8px; }
.provenance-tallies { display: flex; align-items: center; gap: 16px; flex-wrap: wrap; margin-bottom: 6px; }
.provenance-tally { font-size: 12.5px; color: var(--ink-soft); }
.provenance-tally.deny { color: #f87171; }
.provenance-tally.bounce { color: #fbbf24; }
.provenance-num { font-size: 15px; font-weight: 700; color: var(--ink); margin-right: 3px; }
.provenance-fired { font-size: 12px; color: var(--ink-soft); margin: 4px 0; line-height: 1.4; }
.provenance-inforce { font-size: 11.5px; color: var(--ink-faint); margin: 4px 0; line-height: 1.4; }
.provenance-empty { font-size: 12.5px; color: var(--ink-faint); font-style: italic; margin: 0; }
.run-signoff-row { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; margin-top: 10px; }
.run-signoff-done { font-size: 13px; font-weight: 700; color: #4ade80; }
.uow-waive-reason {
  width: 100%; box-sizing: border-box; min-height: 60px; resize: vertical;
  border: 1px solid rgba(202,138,4,0.4); border-radius: 8px; padding: 8px 10px;
  font-size: 12.5px; color: var(--ink); background: #11100f; font-family: inherit;
}

/* ── Part 2: stall-warning banner (live_run.rs + scan.rs) — amber, mirrors
   .uow-review-card's treatment. ── */
.run-stall-warning {
  border: 1px solid rgba(202,138,4,0.45); background: rgba(202,138,4,0.10);
  border-radius: 10px; padding: 10px 12px; margin: 10px 0;
}
/* scan.rs applies this alongside .run-stall-warning (same amber banner, no visual
   difference needed) — kept as its own selector so it's not left undefined. */
.scan-stall-warning { margin: 10px 0; }
.run-stall-warning-head { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
.run-stall-icon { font-size: 14px; color: #fbbf24; }
.run-stall-title { font-size: 12.5px; font-weight: 700; color: var(--ink); flex: 1; }
.btn-stop-stall { flex: none; }
/* A wait the provider asked for (#948), shown in place of the stall warning: a quiet note, not
   an amber warning, because nothing is wrong and the scan retries on its own. */
.scan-provider-wait {
  display: flex; align-items: center; gap: 10px; margin: 10px 0; padding: 8px 12px;
  border: 1px solid var(--line); border-radius: 10px;
}
.scan-provider-wait-icon { font-size: 14px; }
.scan-provider-wait-text { font-size: 12.5px; color: var(--ink); }

/* ── Part 2: run terminal states (live_run.rs) ── */
.run-terminal-failed, .run-terminal-cancelled {
  display: flex; align-items: center; gap: 8px; border-radius: 9px;
  padding: 9px 12px; margin: 10px 0; font-size: 12.5px;
}
.run-terminal-failed { border: 1px solid rgba(220,38,38,0.4); background: rgba(220,38,38,0.10); }
.run-terminal-cancelled { border: 1px solid var(--line); background: var(--paper); color: var(--ink-soft); }
.run-terminal-label { font-weight: 700; color: var(--ink); }
.run-terminal-failed .run-terminal-label { color: #f87171; }
.run-terminal-reason { color: var(--ink-soft); }

/* ── Part 2: waiting-on-you clarify callout (live_run.rs) — amber .uow-review-card
   treatment. ── */
.run-awaiting-clarify {
  border: 1px solid rgba(202,138,4,0.45); background: rgba(202,138,4,0.10);
  border-radius: 10px; padding: 11px 12px; margin: 10px 0;
  display: flex; flex-direction: column; gap: 8px;
}
.run-awaiting-clarify-h { font-size: 12.5px; font-weight: 700; color: var(--ink); margin: 0; line-height: 1.4; }

/* ── Part 2: ModelProfile confirm modal (rules.rs) — reuses the .rule-modal-overlay/
   .rule-modal pattern for a real centered overlay. ── */
.profile-confirm-overlay {
  position: fixed; inset: 0; z-index: 1100; background: rgba(27,26,24,.34);
  display: flex; align-items: center; justify-content: center; padding: 24px;
}
.profile-confirm-modal {
  width: 100%; max-width: 520px; max-height: 84vh; overflow-y: auto;
  background: #16130f; color: var(--ink); border-radius: var(--r-md);
  box-shadow: var(--shadow-pop); padding: 22px 24px;
}
.profile-confirm-title { font-size: 17px; font-weight: 700; color: var(--ink); margin: 0 0 6px; }
.profile-confirm-count { font-size: 12.5px; color: var(--ink-soft); margin: 0 0 12px; }
.profile-confirm-changes { max-height: 240px; overflow-y: auto; border-top: 1px solid var(--line); padding-top: 8px; }
.profile-confirm-change-row { font-size: 12.5px; color: var(--ink-soft); margin: 4px 0; line-height: 1.4; }
.profile-confirm-actions { display: flex; gap: 10px; justify-content: flex-end; margin-top: 16px; }

/* ── Part 2: governance events table (live_run.rs) — styled like .sups-table/.sups-scroll. ── */
.governance-events { margin-top: 14px; }
.governance-events-table { width: 100%; border-collapse: collapse; font-size: 12px; }
.governance-events-table thead th {
  text-align: left; padding: 6px 9px; font-size: 10.5px; font-weight: 800;
  text-transform: uppercase; letter-spacing: .03em; color: var(--ink-faint);
  border-bottom: 1px solid var(--line); background: var(--surface); position: sticky; top: 0;
}
.governance-events-table tbody td { padding: 6px 9px; border-top: 1px solid var(--line-soft); vertical-align: top; color: var(--ink-soft); }
.governance-event-row.severity-warn > td:first-child { box-shadow: inset 3px 0 0 0 #d9a441; }
.governance-event-row.severity-warn { background: rgba(202,138,4,0.06); }
.governance-event-row.severity-critical > td:first-child { box-shadow: inset 3px 0 0 0 #d4332b; }
.governance-event-row.severity-critical { background: rgba(212,51,43,0.08); }

/* ── Part 2: run terminal / phase-finished states + intake repo checkboxes (uow.rs) ── */
.uow-phase-body { display: flex; flex-direction: column; gap: 14px; }
.uow-phase-finished-header { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; }
.uow-phase-finished-label { font-size: 13px; font-weight: 700; color: var(--ink); }
.uow-phase-finish-row { display: flex; align-items: center; gap: 10px; margin-top: 8px; }
.intake-repo-row { display: flex; flex-direction: column; gap: 6px; padding: 7px 0; border-bottom: 1px solid var(--line-soft); }
.intake-repo-check { cursor: pointer; }
.intake-branch-mode { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; margin-left: 22px; font-size: 12.5px; color: var(--ink-soft); }
.intake-context-input {
  width: 100%; box-sizing: border-box; resize: vertical; padding: 8px 10px;
  font-size: 13px; line-height: 1.5; border-radius: 8px; border: 1px solid var(--line);
  background: #11100f; color: var(--ink); font-family: inherit;
}

/* ── Part 2: rule-modal repo scoping checkboxes (rules.rs) — mirrors .emit-toggle. ── */
.rule-modal-repo-scope { display: flex; flex-direction: column; gap: 6px; }
.rule-modal-repo-check { display: inline-flex; align-items: center; gap: 6px; font-size: 12.5px; color: var(--ink-soft); cursor: pointer; }

/* ── Part 2: modality legend (rules.rs) — mirrors .add-to-repo-details/-summary. ── */
.modality-legend { margin: 10px 0 4px; }
.modality-legend-summary {
  font-size: 12.5px; font-weight: 700; color: var(--ink-soft); cursor: pointer;
  padding: 7px 10px; border: 1px solid var(--line); border-radius: 8px;
  background: var(--surface); list-style: none; user-select: none;
}
.modality-legend-summary:hover { color: var(--ink); border-color: var(--accent); }
.modality-legend-list { margin: 8px 0 0; padding: 10px 12px; border: 1px solid var(--line); border-radius: 8px; background: var(--surface); }
.modality-legend-list dt { font-size: 12px; font-weight: 700; color: var(--ink); margin-top: 8px; }
.modality-legend-list dt:first-child { margin-top: 0; }
.modality-legend-list dd { font-size: 12px; color: var(--ink-soft); margin: 2px 0 0; line-height: 1.4; }

/* ── Part 2: Ship / PR / phase / intake / parent-issue / contract / investigation-note
   families (uow.rs) — dark-theme layout: flex rows, --line borders, --surface fills. ── */
.uow-ship-row { border: 1px solid var(--line); background: var(--surface); border-radius: 9px; padding: 10px 12px; margin-bottom: 8px; display: flex; flex-direction: column; gap: 8px; }
.uow-ship-repo { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12.5px; font-weight: 700; color: var(--ink); }
.uow-ship-status { display: flex; gap: 10px; flex-wrap: wrap; }
.uow-ship-step { font-size: 11.5px; font-weight: 600; padding: 2px 8px; border-radius: 999px; }
.uow-ship-step.done { background: rgba(22,163,74,0.18); color: #4ade80; }
.uow-ship-all-row { margin-top: 10px; }
/* A delivery control with its refusal notice directly under it (#785). */
.delivery-control { display: flex; flex-direction: column; align-items: flex-start; gap: 6px; }
.delivery-notice { display: flex; flex-direction: column; align-items: flex-start; gap: 6px; max-width: 460px; border: 1px solid var(--line); border-left: 3px solid var(--accent); background: var(--surface); border-radius: 8px; padding: 8px 10px; }
.delivery-notice-text { margin: 0; font-size: 12.5px; color: var(--ink); }

.uow-pr-panel { display: flex; flex-direction: column; gap: 10px; }
.uow-pr-head { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
.uow-pr-num { font-size: 13px; font-weight: 700; color: var(--ink); }
.uow-pr-state { font-size: 11px; font-weight: 700; text-transform: uppercase; letter-spacing: .03em; color: var(--accent-ink); background: var(--accent-wash); padding: 2px 7px; border-radius: 5px; }
.uow-pr-checks { display: flex; gap: 12px; flex-wrap: wrap; align-items: center; }
.uow-pr-check { font-size: 12.5px; font-weight: 600; }
.uow-pr-check.pass { color: #4ade80; }
.uow-pr-check.fail { color: #f87171; }
.uow-pr-check.pending { color: #fbbf24; }
.uow-pr-comments { display: flex; flex-direction: column; gap: 6px; }

.uow-dev-section { margin-top: 16px; border-top: 1px solid var(--line-soft); padding-top: 12px; }
.uow-contract-section { margin-top: 16px; border-top: 1px solid var(--line-soft); padding-top: 12px; display: flex; flex-direction: column; gap: 8px; }
/* Modifier: the "contract required before Development" guard reads as an attention block. */
.uow-contract-block { border-left: 3px solid var(--accent); background: var(--accent-wash); border-radius: 0 9px 9px 0; }
.uow-contract-boundary { display: flex; align-items: center; gap: 8px; font-size: 12.5px; color: var(--ink-soft); cursor: pointer; }
.uow-contract-actions { display: flex; gap: 8px; align-items: center; }

.wi-set-parent { margin-top: 12px; padding-top: 12px; border-top: 1px solid var(--line-soft); display: flex; flex-direction: column; gap: 6px; }
.wi-set-parent-h { font-size: 12px; font-weight: 700; color: var(--ink); margin: 0; }
.wi-set-parent-row { display: flex; gap: 8px; align-items: flex-start; }
.wi-set-parent-row .govdev-parent-id-input { flex: 1; min-width: 0; }

.govdev-parent-id-row { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
.govdev-parent-id-label { font-size: 12px; font-weight: 600; color: var(--ink-soft); }
.govdev-parent-id-input { min-width: 140px; padding: 6px 9px; border-radius: 8px; border: 1px solid var(--line); background: var(--surface); color: var(--ink); font-size: 12.5px; }

.authoring-parent { margin-top: 16px; border: 1px solid var(--line); border-radius: 10px; background: var(--surface); padding: 14px 16px; }
.govdev-new-uow-area { margin-bottom: 6px; }

/* ── Part 2: sign-off read-out val/none (uow.rs UowPanel) ── */
.uow-signoff-val { font-size: 12px; color: #4ade80; font-weight: 600; }
.uow-signoff-none { font-size: 12px; color: var(--ink-faint); font-style: italic; }

/* ── Part 2: rendered-markdown panels (uow.rs draft preview + investigation note) —
   mirrors .chat-turn-text.md's block styling. ── */
.chat-md { font-size: 13px; line-height: 1.55; color: var(--ink); }
.chat-md p { margin: 6px 0; }
.chat-md p:first-child { margin-top: 0; }
.chat-md p:last-child { margin-bottom: 0; }
.chat-md ul, .chat-md ol { margin: 6px 0; padding-left: 20px; }
.chat-md li { margin: 2px 0; }
.chat-md code { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11.5px; background: var(--accent-wash); padding: 1px 5px; border-radius: 4px; }
.chat-md pre { background: var(--paper); border: 1px solid var(--line); border-radius: 6px; padding: 8px 10px; overflow-x: auto; margin: 6px 0; }
.chat-md pre code { background: none; padding: 0; }

/* ── Part 2: scan coverage notes (scan.rs) — a card matching .scan-stacks. ── */
.scan-coverage-notes { margin: 12px 0; padding: 10px 12px; border: 1px solid var(--line); border-radius: 8px; background: var(--surface); }
.scan-coverage-summary { display: flex; align-items: center; gap: 8px; cursor: pointer; }
.scan-coverage-notes-title { font-size: 12px; font-weight: 700; color: var(--ink); }
.scan-coverage-count { font-size: 11px; font-weight: 600; color: var(--ink-soft); border: 1px solid var(--line); border-radius: 10px; padding: 0 7px; }
/* The open body scrolls inside itself so the page never grows by hundreds of lines. Every row is a
   grid with the same fixed columns (tool, repo, message) and a vertical divider between them, so
   every message starts at the same x. */
.scan-coverage-grid { display: flex; flex-direction: column; margin-top: 8px; max-height: 320px; overflow-y: auto; border-top: 1px solid var(--line); }
.scan-coverage-note, .scan-coverage-group-head { display: grid; grid-template-columns: 110px 230px minmax(0, 1fr); align-items: start; font-size: 12px; border-bottom: 1px solid var(--line); text-align: left; }
.scan-coverage-group-head { cursor: pointer; list-style-position: inside; }
.scan-coverage-note > span, .scan-coverage-group-head > span { padding: 3px 8px; min-width: 0; }
.scan-coverage-note > span + span, .scan-coverage-group-head > span + span { border-left: 1px solid var(--line); }
.scan-coverage-note-tool, .scan-coverage-note-repo { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.scan-coverage-note-tool { font-weight: 700; color: var(--ink); font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
.scan-coverage-note-repo { font-weight: 600; color: var(--ink); font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
.scan-coverage-note-msg { color: var(--ink-soft); overflow-wrap: anywhere; }
.scan-coverage-group-repos { margin: 0; padding: 2px 0 4px 118px; list-style: none; font-size: 12px; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; border-bottom: 1px solid var(--line); }
.scan-coverage-group-repos li { padding: 1px 8px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 230px; }
/* The pre-start check's not-read files: a collapsed container whose open body scrolls. */
.not-read-groups { margin: 8px 0; }
.not-read-rows-body { max-height: 320px; overflow-y: auto; margin-top: 6px; border-top: 1px solid var(--line); text-align: left; }
.not-read-row { border-bottom: 1px solid var(--line); }
.not-read-row-toggle { display: block; width: 100%; text-align: left; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

/* ── A long text from data (long_text.rs): the first sentence, a button, and the rest in paragraphs.
   `hidden` wins over a display of the class, so nothing here sets one without `:not([hidden])`. ── */
.long-text, .long-list { display: block; min-width: 0; white-space: normal; overflow-wrap: anywhere; }
.long-par { display: block; white-space: pre-wrap; max-width: 78ch; }
.long-par + .long-par, .long-items + .long-par, .long-rest:not([hidden]) { margin-top: 8px; }
.long-rest:not([hidden]) { display: block; }
.long-items { display: block; margin: 4px 0 0; }
.long-item:not([hidden]) { display: block; position: relative; padding-left: 14px; margin-top: 3px; white-space: pre-wrap; max-width: 78ch; }
.long-item::before { content: "\2022"; position: absolute; left: 2px; color: var(--ink-faint); }
.long-controls { display: flex; flex-wrap: wrap; gap: 4px 14px; margin: 3px 0; }
.long-toggle {
  background: none; border: 0; padding: 2px 0; font: inherit; font-size: 12px; font-weight: 600;
  font-style: normal; color: var(--accent-ink); cursor: pointer; text-decoration: underline;
  text-underline-offset: 2px;
}
.long-toggle:hover { text-decoration-thickness: 2px; }
.long-block-head {
  display: flex; align-items: center; gap: 8px; width: 100%; background: none; border: 0; padding: 2px 0;
  font: inherit; font-weight: 700; font-size: 12px; color: inherit; text-align: left; cursor: pointer;
}
.long-block-count { font-size: 11px; font-weight: 600; border: 1px solid var(--line); border-radius: 10px; padding: 0 7px; }
.rule-ref {
  background: none; border: 0; padding: 0; font: inherit; font-weight: 600; color: var(--accent-ink);
  cursor: pointer; text-decoration: underline; text-underline-offset: 2px; overflow-wrap: anywhere; text-align: left;
}
.long-toggle:focus-visible, .long-block-head:focus-visible, .rule-ref:focus-visible, .rule-opt-pick:focus-visible {
  outline: 2px solid var(--accent-ink); outline-offset: 2px;
}
.rule-modal-overlay.nav-overlay[data-overlay="rule-text"] { z-index: 1300; }
.rule-reader-title { margin: 0 0 14px; font-size: 15px; line-height: 1.45; }
.rule-reader-option { display: flex; gap: 8px; align-items: center; margin: 0 0 6px; font-weight: 700; }
.rule-reader { font-size: 13.5px; line-height: 1.55; }
/* A printed plan, a bundle or a report: its own box, which wraps and scrolls. */
.scan-diagnostic-preview, .scan-resume-plan-text, .preflight-text pre, .uow-investigation-note > .chat-md,
.authoring-preview > .chat-md, .design-draft-body, .design-proposed-body {
  max-height: 60vh; overflow: auto; white-space: pre-wrap; overflow-wrap: anywhere;
}
.uow-investigation-note > .chat-md, .authoring-preview > .chat-md, .design-draft-body, .design-proposed-body { white-space: normal; }

/* `.test-flag` was the "Test" chip the removed "Needs review" cell renderer drew for an
   `in_test` row (design §9.3). The Confidence column keeps that state — `confidence_tag`
   returns `test` first, before any confidence reading — and renders it as chorale's own
   yellow badge, so the hand-rolled chip and its rule are gone with the renderer. */

/* ── Part 1.5: research chat context-visibility strip (ChatBubble "what this
   assistant can see" panel) + the small "New chat" affordance — new since the
   panel had no dark-themed precedent to reuse verbatim. ── */
.chat-context {
  padding: 8px 12px; border-bottom: 1px solid var(--line); background: var(--paper); font-size: 11px;
  /* Bounded inside the panel (#1558): the list scrolls, the toggle and the input stay on screen. */
  display: flex; flex-direction: column; flex: 0 1 auto; min-height: 0; max-height: 45%;
}
.chat-head, .chat-compose, .chat-disclaimer { flex-shrink: 0; }
.chat-context-title { font-weight: 700; color: var(--ink-soft); margin-bottom: 4px; flex-shrink: 0; }
.chat-context-project { color: var(--ink); font-weight: 600; margin-bottom: 4px; flex-shrink: 0; }
.chat-context-blocked {
  margin-top: 6px; padding: 4px 8px; border-radius: 6px; color: var(--ink);
  background: var(--accent-wash); border: 1px solid rgba(202,138,4,0.35);
}
.chat-context-list { display: flex; flex-direction: column; gap: 2px; flex: 1 1 auto; min-height: 0; overflow-y: auto; }
.chat-context-row { display: flex; align-items: center; gap: 6px; color: var(--ink-soft); }
.chat-context-dot { color: var(--ink-faint); }
.chat-context-dot.on { color: #4ade80; }
.chat-context-finding {
  display: flex; align-items: center; gap: 6px; margin-top: 4px; padding: 4px 8px;
  background: var(--accent-wash); border-radius: 6px; border: 1px solid rgba(202,138,4,0.35);
  color: var(--ink); flex-wrap: wrap;
}
.chat-context-finding-icon { color: #fbbf24; }
.chat-context-toggle {
  align-self: flex-start; margin-top: 4px; flex-shrink: 0; background: none; border: none;
  color: var(--accent-ink); font-size: 11px; font-weight: 600; cursor: pointer;
  padding: 0; text-decoration: underline;
}
.chat-clear-btn {
  font-size: 11px; color: var(--ink-faint); background: none;
  border: 1px solid var(--line); border-radius: 6px; padding: 4px 9px; cursor: pointer;
  transition: color .15s var(--ease), border-color .15s var(--ease);
}
.chat-clear-btn:hover { color: var(--ink-soft); border-color: var(--ink-faint); }

/* ── The in-app code viewer (cockpit/viewer.rs; WORK_ORDER_REVIEW_SPEED.md A.1 to A.9) ──
   A full-window overlay over the Queue. Colours are the theme's own variables, so a dark or
   light pass changes it with the rest of the app. `--code-line-h` is set inline from
   `CODE_LINE_H_PX`: scrollTop maps to a line by arithmetic, so the line height is FIXED. */
.cv-overlay { z-index: 1090; padding: 14px; align-items: stretch; justify-content: stretch; }
.cv-panel {
  --cv-sev: var(--ink-faint);
  display: flex; flex-direction: column; flex: 1 1 auto; min-width: 0; min-height: 0;
  background: #16130f; color: var(--ink); border-radius: var(--r-md); box-shadow: var(--shadow-pop);
  border: 1px solid var(--line); outline: none; overflow: hidden;
}
.cv-panel:focus { border-color: var(--accent); }
.cv-empty { align-items: center; justify-content: center; gap: 10px; }
.cv-head {
  display: flex; align-items: center; flex-wrap: wrap; gap: 8px; padding: 8px 12px;
  border-bottom: 1px solid var(--line); font-size: 12px;
}
.cv-repo, .cv-rev, .cv-path { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
.cv-repo { color: var(--ink-soft); }
.cv-rev { color: var(--ink-faint); }
.cv-path { color: var(--ink); font-weight: 700; }
.cv-sep { color: var(--ink-faint); }
.cv-pos { color: var(--ink-soft); }
.cv-rule { margin-left: auto; font-weight: 700; color: var(--ink-soft); }
.cv-rule.critical { color: var(--danger-color); }
.cv-rule.high { color: var(--warning-color); }
.cv-rule.medium { color: var(--accent); }
.cv-close { margin-left: 4px; }
.cv-banner { padding: 6px 12px; font-size: 12px; border-bottom: 1px solid var(--line); }
.cv-banner-amber { color: var(--warning-color); background: var(--accent-wash); border-bottom-color: var(--warning-color); }
.cv-banner-muted { color: var(--ink-faint); }
.cv-status { padding: 4px 12px; font-size: 12px; color: var(--accent); border-bottom: 1px solid var(--line); }
.cv-note { padding: 18px 16px; font-size: 13px; color: var(--ink-soft); overflow: auto; }
.cv-note-text { margin: 0 0 10px; color: var(--ink); }
.cv-note-btn { margin-bottom: 10px; }
.cv-deleted .cv-note-text { color: var(--warning-color); }

/* The body: the scroll container and the minimap strip beside it. */
.cv-body { position: relative; display: flex; flex: 1 1 auto; min-height: 0; }
.cv-scroll { flex: 1 1 auto; min-width: 0; overflow: auto; }
.cv-lines {
  min-width: max-content; box-sizing: content-box;
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px;
}
.cv-line {
  display: flex; align-items: stretch; height: var(--code-line-h); line-height: var(--code-line-h);
  white-space: pre; --cv-sev: var(--ink-faint);
}
/* The enclosing block is a soft band; the violation line is the strong highlight with a left
   border in the finding's severity colour. */
.cv-line-band { background: var(--accent-wash); }
.cv-line-hit { background: rgba(202, 138, 4, 0.30); box-shadow: inset 3px 0 0 var(--cv-sev); }
.cv-line-cursor { outline: 1px dotted var(--ink-faint); outline-offset: -1px; }
.cv-gutter {
  position: sticky; left: 0; z-index: 1; flex: 0 0 22px; display: flex; align-items: center;
  justify-content: center; background: #16130f;
}
.cv-num {
  position: sticky; left: 22px; z-index: 1; flex: 0 0 auto; min-width: 52px; padding: 0 10px;
  text-align: right; color: var(--ink-faint); background: #16130f; user-select: none; cursor: pointer;
}
.cv-num:hover { color: var(--ink); }
.cv-code { flex: 1 0 auto; padding: 0 16px 0 8px; color: var(--ink); }
.cv-more { color: var(--ink-faint); font-style: italic; }

/* Severity colours: the ones the Severity badge uses. */
.cv-sev-critical { --cv-sev: var(--danger-color); }
.cv-sev-high { --cv-sev: var(--warning-color); }
.cv-sev-medium { --cv-sev: var(--accent); }
.cv-sev-low { --cv-sev: var(--ink-faint); }

/* Other findings in this file: a solid dot while open, hollow once decided. */
.cv-mark {
  position: relative; width: 10px; height: 10px; padding: 0; border-radius: 50%;
  border: 2px solid var(--cv-sev); background: var(--cv-sev); cursor: pointer;
}
.cv-mark:disabled { cursor: default; }
.cv-mark-hollow { background: transparent; }
.cv-count {
  position: absolute; left: 9px; top: -7px; font-size: 9px; line-height: 1; color: var(--ink);
  background: #16130f; border-radius: 6px; padding: 1px 3px;
}

/* The minimap: the same dots at file scale. */
.cv-minimap { position: relative; flex: 0 0 14px; background: #120f0c; border-left: 1px solid var(--line); }
.cv-mini {
  position: absolute; left: 3px; width: 8px; height: 8px; border-radius: 50%;
  border: 2px solid var(--cv-sev); background: var(--cv-sev);
}
.cv-mini.cv-mark-hollow { background: transparent; }
.cv-mini-cur { position: absolute; left: 0; width: 14px; height: 2px; background: var(--ink); }

/* Syntax tokens, on the theme's own variables. */
.tok-keyword { color: var(--accent); }
.tok-string { color: var(--good); }
.tok-comment { color: var(--ink-faint); font-style: italic; }
.tok-number { color: var(--warning-color); }
.tok-function { color: var(--accent-ink); font-weight: 600; }
.tok-type { color: var(--ink-soft); font-weight: 600; }
.tok-variable { color: var(--ink); }
.tok-property { color: var(--ink-soft); }
.tok-punctuation { color: var(--ink-faint); }
.tok-operator { color: var(--ink-soft); }

.cv-help { padding: 8px 14px; border-top: 1px solid var(--line); font-size: 12px; }
.cv-help table { border-collapse: collapse; }
.cv-help td { padding: 2px 14px 2px 0; color: var(--ink-soft); }
.cv-help-keys { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; color: var(--ink); white-space: nowrap; }
.cv-undo, .cv-prompt, .cv-goto { margin: 0; border-radius: 0; border-left: 0; border-right: 0; padding: 6px 12px; }
.cv-goto { display: flex; align-items: center; gap: 8px; border-top: 1px solid var(--line); }
.cv-goto-input { width: 140px; }
.cv-goto-error { color: var(--warning-color); font-size: 12px; }
.cv-keys { padding: 5px 12px; font-size: 11px; border-top: 1px solid var(--line); color: var(--ink-faint); }
.cv-keys.armed { color: var(--ink-soft); }

/* The main row: the code (or a note) and, when `S` was pressed, the references list. The popover
   floats over its lower left. */
.cv-main { position: relative; display: flex; flex: 1 1 auto; min-height: 0; min-width: 0; }
.cv-main > .cv-body, .cv-main > .cv-note { flex: 1 1 0; min-width: 0; }
.cv-refchip {
  font-size: 11px; padding: 1px 7px; border-radius: 999px; border: 1px solid var(--accent);
  color: var(--accent);
}

/* In-file search: the field, and the matches (the current one stronger). */
.cv-search {
  display: flex; align-items: center; gap: 8px; padding: 6px 12px;
  border-bottom: 1px solid var(--line);
}
.cv-search-input { width: 280px; }
.cv-search-status { font-size: 12px; color: var(--ink-soft); }
.cv-match { background: rgba(120, 170, 255, 0.28); border-radius: 2px; }
.cv-match-cur { background: rgba(120, 170, 255, 0.62); outline: 1px solid var(--accent); }

/* Symbol references: a list at the right of the code. */
.cv-symbol-input { width: 260px; }
.cv-refs {
  flex: 0 0 380px; display: flex; flex-direction: column; min-height: 0;
  border-left: 1px solid var(--line); background: #120f0c; font-size: 12px;
}
.cv-refs-head { padding: 8px 10px; color: var(--ink); font-weight: 700; border-bottom: 1px solid var(--line); }
.cv-refs-note { padding: 10px; color: var(--ink-soft); }
.cv-refs-list { flex: 1 1 auto; min-height: 0; overflow: auto; }
.cv-ref { padding: 4px 10px; cursor: pointer; border-bottom: 1px solid var(--line); }
.cv-ref:hover { background: var(--accent-wash); }
.cv-ref-sel { background: var(--accent-wash); box-shadow: inset 3px 0 0 var(--accent); }
.cv-ref-loc { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; color: var(--ink); }
.cv-ref-text {
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace; color: var(--ink-soft);
  white-space: pre; overflow: hidden; text-overflow: ellipsis;
}
.cv-refs-keys { padding: 5px 10px; color: var(--ink-faint); border-top: 1px solid var(--line); }

/* The stacked group view (cockpit/stack.rs; WORK_ORDER_REVIEW_SPEED.md B.2). The overlay layers,
   lowest to highest, by explicit z-index and not by source order:
     1085  .sk-overlay          this view
     1090  .cv-overlay          the code viewer, which a card opens ABOVE the stack (Esc comes back)
     1100  .rule-modal-overlay  the rule hub and the finding modal, which open above both
   The stack carries `rule-modal-overlay` for its backdrop, so the selector is doubled to beat
   that rule's 1100 whatever order the stylesheet is concatenated in. */
/* A screen slides in from the side it lies on. It does not fade: the dark ground would show through.
   Nothing is left on the element at the end, so what is fixed inside it stays fixed to the window. */
@keyframes nav-from-right { from { transform: translateX(var(--nav-shift)); } }
@keyframes nav-from-left { from { transform: translateX(calc(-1 * var(--nav-shift))); } }
@keyframes nav-appear { from { opacity: 0; } }
@keyframes nav-rise { from { transform: translateY(var(--nav-rise)); } }
.cockpit[data-nav-direction="forward"] > .cockpit-scroll { animation: nav-from-right var(--nav-time) var(--nav-curve); }
.cockpit[data-nav-direction="back"] > .cockpit-scroll { animation: nav-from-left var(--nav-time) var(--nav-curve); }
.rule-modal-overlay.nav-overlay { animation: nav-appear var(--nav-time) var(--nav-curve); backdrop-filter: blur(3px); }
.nav-overlay-panel { animation: nav-rise var(--nav-time) var(--nav-curve); }
/* The setting of the system wins over every theme. */
@media (prefers-reduced-motion: reduce) {
  :root { --nav-time: 0s !important; }
  .cockpit > .cockpit-scroll, .rule-modal-overlay.nav-overlay, .nav-overlay-panel { animation: none !important; }
}

/* The frame of everything that opens over a screen (overlay.rs). It lies below the dialogs, so a
   question asked from inside it is on top of it. */
.rule-modal-overlay.nav-overlay { z-index: 1080; }
.nav-overlay-panel {
  display: flex; flex-direction: column; width: 100%; max-width: 980px; max-height: 88vh;
  background: var(--surface); color: var(--ink); border: 1px solid var(--line);
  border-radius: var(--r-md); box-shadow: var(--shadow-pop); outline: none;
}
.nav-overlay-title { margin: 0; padding: 16px 22px 12px; font-size: 18px; border-bottom: 1px solid var(--line); }
.nav-overlay-body { flex: 1 1 auto; min-height: 0; overflow: auto; padding: 16px 22px; }
.nav-overlay-foot { padding: 10px 22px; border-top: 1px solid var(--line); }
.settings-part { margin-top: 18px; padding-top: 14px; border-top: 1px solid var(--line); outline: none; }
.settings-part:focus-visible, .backend-editor:focus-visible { outline: 2px solid var(--accent); outline-offset: 4px; }
.this-run-line { display: flex; flex-wrap: wrap; align-items: baseline; gap: 6px; margin: 10px 0; }
.open-the-setting { margin-top: 8px; }

.rule-modal-overlay.sk-overlay { z-index: 1085; }
.sk-head { gap: 10px; }
.sk-label { font-weight: 700; overflow-wrap: anywhere; }
.sk-summary { margin-left: auto; }
.sk-actions {
  display: flex; flex-wrap: wrap; gap: 8px; padding: 8px 12px; border-bottom: 1px solid var(--line);
}
.sk-list { flex: 1 1 auto; min-height: 0; overflow: auto; padding: 10px 12px; }
.sk-card {
  --cv-sev: var(--ink-faint);
  border: 1px solid var(--line); border-radius: 8px; padding: 8px 10px; margin-bottom: 10px;
  background: #1b1813; cursor: default;
}
.sk-card-sel { border-color: var(--accent); box-shadow: inset 3px 0 0 var(--accent); }
.sk-card-head { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; margin-bottom: 6px; }
.sk-check {
  flex: 0 0 auto; width: 16px; height: 16px; border-radius: 4px; border: 2px solid var(--ink-faint);
  box-sizing: border-box; cursor: pointer; position: relative;
}
.sk-check-on { border-color: var(--accent); background: var(--accent); }
.sk-check-on::after {
  content: ""; position: absolute; left: 3px; top: 0; width: 4px; height: 8px;
  border: solid #16130f; border-width: 0 2px 2px 0; transform: rotate(45deg);
}
.sk-dot { flex: 0 0 auto; width: 10px; height: 10px; border-radius: 50%; background: var(--cv-sev); }
.sk-loc { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; color: var(--ink); font-size: 12px; }
.sk-status { margin-left: auto; }
.sk-ctx, .sk-snippet { margin: 0; }
.sk-snippet { white-space: pre-wrap; overflow-wrap: anywhere; }

/* The finding popover: at most eight short lines. */
.cv-popover {
  position: absolute; left: 96px; bottom: 10px; z-index: 3; max-width: 520px;
  padding: 8px 12px; background: #1d1913; color: var(--ink); font-size: 12px;
  border: 1px solid var(--line); border-radius: var(--r-md); box-shadow: var(--shadow-pop);
}
.cv-popover-pinned { border-color: var(--accent); }
.cv-pop-line { margin: 2px 0; display: flex; flex-wrap: wrap; align-items: center; gap: 6px; }
.cv-pop-rule, .cv-pop-link {
  background: transparent; border: 0; padding: 0; cursor: pointer; color: var(--accent);
  font: inherit; font-weight: 700; text-decoration: underline;
}
.cv-pop-link { font-weight: 400; margin-right: 6px; }
.cv-pop-auth { color: var(--ink-soft); }
.cv-pop-headline { font-weight: 700; }
.cv-pop-directive { color: var(--ink-soft); }
.cv-pop-review { color: var(--warning-color); }
.cv-pop-dim, .cv-pop-prev { color: var(--ink-faint); }
.cv-pop-sev.critical { color: var(--danger-color); }
.cv-pop-sev.high { color: var(--warning-color); }
.cv-pop-sev.medium { color: var(--accent); }
.finding-ctx-door { margin: 6px 0; }
.pane-code-link { cursor: pointer; background: transparent; }
.pane-code-link:hover { border-color: var(--accent); color: var(--ink); }

/* The review command palette (cockpit/palette.rs; WORK_ORDER_REVIEW_SPEED.md B.8). It opens only
   over the Queue (the viewer and the stacked view refuse it), so it sits below both, at 1080;
   `.rule-modal-overlay` carries the backdrop and 1100, so the selector is doubled to beat it. */
.rule-modal-overlay.pal-overlay { z-index: 1080; align-items: flex-start; padding-top: 12vh; }
.pal-panel {
  width: min(560px, 100%); max-height: 70vh; display: flex; flex-direction: column;
  background: #1d1913; border: 1px solid var(--line); border-radius: var(--r-md);
  box-shadow: var(--shadow-pop); overflow: hidden;
}
.pal-input { width: 100%; box-sizing: border-box; border: 0; border-bottom: 1px solid var(--line); border-radius: 0; padding: 12px 14px; font-size: 14px; }
.pal-list { flex: 1 1 auto; min-height: 0; overflow: auto; padding: 4px 0; }
.pal-row {
  display: flex; align-items: center; gap: 12px; padding: 7px 14px; cursor: pointer; color: var(--ink);
}
.pal-row:hover { background: var(--accent-wash); }
.pal-row-sel { background: var(--accent-wash); box-shadow: inset 3px 0 0 var(--accent); }
.pal-label { flex: 1 1 auto; min-width: 0; overflow-wrap: anywhere; }
.pal-hint {
  flex: 0 0 auto; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11px;
  color: var(--ink-soft); border: 1px solid var(--line); border-radius: 4px; padding: 1px 6px;
}
.pal-empty { margin: 0; padding: 10px 14px; color: var(--ink-soft); }
.pal-keys { margin: 0; padding: 6px 14px; font-size: 11px; color: var(--ink-faint); border-top: 1px solid var(--line); }

/* The inspection walkthrough (walkthrough.rs; docs/design/2026-10-27_inspection-walkthrough.md). The
   popup and its highlight are fixed layers under the dialogs (1100) and the palette (1080): while
   one of those is open the host does not draw them at all. The ring never takes a click. */
.tour-ring {
  position: fixed; z-index: 1040; pointer-events: none; border-radius: var(--r-sm);
  box-shadow: 0 0 0 2px var(--accent), 0 0 0 6px var(--accent-wash), 0 0 18px rgba(202,138,4,0.35);
}
.tour-pop {
  position: fixed; z-index: 1041; width: 340px; max-width: calc(100vw - 24px); box-sizing: border-box;
  background: #1d1913; border: 1px solid var(--accent); border-radius: var(--r-md);
  box-shadow: var(--shadow-pop); padding: 12px 14px; color: var(--ink);
}
.tour-pop:focus { outline: 2px solid var(--accent-ink); outline-offset: 2px; }
.tour-corner { right: 24px; bottom: 24px; }
.tour-arrow {
  position: absolute; width: 12px; height: 12px; background: #1d1913; transform: rotate(45deg);
  margin-left: -6px;
}
.tour-below .tour-arrow { top: -7px; border-left: 1px solid var(--accent); border-top: 1px solid var(--accent); }
.tour-above .tour-arrow { bottom: -7px; border-right: 1px solid var(--accent); border-bottom: 1px solid var(--accent); }
.tour-head { margin-bottom: 4px; }
.tour-count { font-size: 11px; letter-spacing: 0.04em; text-transform: uppercase; color: var(--ink-soft); }
.tour-title { margin: 0 0 4px; font-size: 14px; font-weight: 600; color: var(--ink); }
.tour-body { margin: 0 0 8px; font-size: 13px; line-height: 1.45; color: var(--ink-soft); }
.tour-how { margin: 0 0 8px; font-size: 12px; line-height: 1.4; color: var(--accent); }
.tour-actions { display: flex; align-items: center; gap: 8px; }
.tour-spacer { flex: 1 1 auto; }
.tour-sr {
  position: absolute; width: 1px; height: 1px; margin: -1px; padding: 0; overflow: hidden;
  clip: rect(0 0 0 0); white-space: nowrap; border: 0;
}
.tour-switch-row { display: flex; align-items: center; gap: 10px; margin-top: 8px; }
.tour-switch {
  position: relative; width: 36px; height: 20px; padding: 0; border-radius: 10px; cursor: pointer;
  background: var(--line); border: 1px solid var(--line);
}
.tour-switch-knob {
  position: absolute; top: 2px; left: 2px; width: 14px; height: 14px; border-radius: 50%;
  background: var(--ink-soft); transition: left 0.15s var(--ease);
}
.tour-switch-on { background: var(--accent-wash); border-color: var(--accent); }
.tour-switch-on .tour-switch-knob { left: 18px; background: var(--accent); }
.tour-switch:focus-visible { outline: 2px solid var(--accent-ink); outline-offset: 2px; }
.tour-switch-label { font-size: 13px; color: var(--ink); }
.tour-switch-hint { font-size: 12px; color: var(--ink-faint); }
.tour-offer {
  margin: 0 0 16px; padding: 12px 14px; border: 1px solid var(--accent); border-radius: var(--r-md);
  background: var(--accent-wash);
}
.tour-offer-q { margin: 0 0 2px; font-size: 14px; font-weight: 600; color: var(--ink); }
.tour-offer-sub { margin: 0 0 8px; font-size: 13px; color: var(--ink-soft); }
.tour-offer-actions { display: flex; gap: 8px; justify-content: flex-end; }

/* ── The review tree, shell and export gate (review UI spec sections 2, 4, 5 and 10) ───────────
   Chips sit beside `.kind-chip` and take its sizing. Each class is one row of the spec's chip
   table; the markers column draws at most two and folds the rest into a "+N". */
.mark-esc, .mark-cand, .mark-over, .mark-outlier, .mark-new, .mark-stale, .mark-moved,
.mark-held, .mark-dup, .mark-qc, .mark-edited, .mark-also, .mark-carried, .mark-fp, .mark-kept {
  display: inline-block; font-size: 10px; font-weight: 800; letter-spacing: .03em;
  border-radius: 999px; padding: 1px 8px; white-space: nowrap; border: 1px solid transparent;
}
/* Escalated: solid amber fill, dark text. */
.mark-esc { background: var(--accent); border-color: var(--accent); color: #1a1816; }
/* Below the line: a hollow amber outline. */
.mark-cand { background: transparent; border-color: var(--accent); color: var(--accent); }
/* Over budget: amber fill with a thin red underline. */
.mark-over { background: var(--accent); border-color: var(--accent); border-bottom: 2px solid var(--danger-color); color: #1a1816; }
/* Outlier: a hollow orange outline carrying the reason in words. */
.mark-outlier { background: transparent; border-color: var(--warning-color); color: var(--warning-color); }
/* New since decision: an orange dot and the date. */
.mark-new { background: transparent; color: var(--warning-color); padding-left: 2px; }
/* Stale and moved: gray fill. */
.mark-stale, .mark-moved { background: #3a3530; border-color: var(--line); color: var(--ink-soft); }
/* Held: a red outline and a lock. */
.mark-held { background: transparent; border-color: var(--danger-color); color: var(--danger-color); }
/* Possible false positive: a dashed violet outline, so it reads as a question and not a verdict.
   The reasons are its hover text and the detail's lines. */
.mark-fp { background: transparent; border: 1px dashed #a78bfa; color: #c4b5fd; cursor: help; }
.site-detail-same-place-item { margin-right: 8px; }
.site-detail-same-place-link { max-width: 100%; }
/* Possible duplicate (the engine's link or another cause at the same place): a gray outline. The
   other row is its hover text and the detail's "Possible duplicate of" line. */
.mark-dup { background: transparent; border-color: var(--ink-faint); color: var(--ink-soft); cursor: help; }
/* Also matches (a row that carries other rules at its place) and carried (a row another row at
   its place carries): gray outlines, so neither reads as a warning. */
.mark-also { background: transparent; border-color: var(--accent); color: var(--ink-soft); }
.mark-carried { background: transparent; border-color: var(--ink-faint); color: var(--ink-faint); }
/* Engine Check: the default badge (the Engine Check lane only). */
.mark-qc { background: var(--line); color: var(--ink-soft); }
/* Reviewer edited: a green outline. */
.mark-edited { background: transparent; border-color: var(--good); color: var(--good); }
.mark-fold { font-size: 10px; font-weight: 800; color: var(--ink-faint); cursor: help; margin-left: 2px; }
.mark-cell { display: inline-flex; align-items: center; gap: 4px; flex-wrap: wrap; }
/* Rows: an escalated row adds a 3px amber bar on the left (under a critical row's red one), and a
   held row a red dotted bottom border. Nothing else colours a whole row. */
.site-row.finding-row-critical { box-shadow: inset 3px 0 0 var(--danger-color); }
.site-row.row-escalated { box-shadow: inset 3px 0 0 var(--accent); }
.site-row.finding-row-critical.row-escalated { box-shadow: inset 3px 0 0 var(--danger-color), inset 6px 0 0 var(--accent); }
.site-row.row-held td { border-bottom: 1px dotted var(--danger-color); }
/* A carried row is a pointer to the row that decides it: dimmed, still readable and clickable. */
.site-row.row-carried td { opacity: .65; }
.site-row.row-carried td.col-markers, .site-row.row-carried td.col-dec { opacity: 1; }
.carried-pointer { color: var(--ink-soft); }
.dec-carried-note { display: block; font-size: 10px; color: var(--ink-faint); }
.site-detail-carries { margin: 6px 0 8px; padding: 6px 8px; border: 1px solid var(--line); border-radius: 6px; }
.site-detail-carried-rule { display: flex; align-items: center; flex-wrap: wrap; gap: 6px; padding: 3px 0; font-size: 12px; }
.site-detail-carried-rule .carried-rule-id { font-family: var(--font-mono, monospace); }
.site-detail-carried-rule .carried-stage1, .site-detail-carried-rule .carried-escalation { color: var(--ink-soft); }

.review-shell { width: 100%; max-width: 1440px; padding: 0 16px; box-sizing: border-box; }
/* The Inspection page keeps to 1180px for its forms. With the review open its table and pane need
   the window (#1714): at 1180px the table was narrower than its own columns. */
.onboard:has(.review-shell) { max-width: 1800px; }
.onboard .review-shell { max-width: none; padding: 0; }
.review-shell .triage-tab[disabled] { opacity: .55; cursor: default; }
.lane-note { font-size: 11px; color: var(--ink-faint); margin-left: 4px; }
.review-strip { margin: 0 0 10px; }
.strip-tasks { font-weight: 600; }
.strip-held { color: var(--danger-color); font-weight: 700; }
.strip-held-zero { color: var(--ink-faint); }
.review-loading { color: var(--ink-faint); font-size: 13px; margin: 6px 0 10px; }
.review-banner {
  display: flex; align-items: center; gap: 10px; margin: 6px 0 10px; padding: 8px 10px;
  border: 1px solid var(--danger-color); border-radius: 4px; color: var(--ink);
  background: rgba(220, 38, 38, 0.10);
}
.review-banner-msg { flex: 1 1 auto; min-width: 0; font-size: 13px; }
.review-note {
  margin: 6px 0 10px; padding: 8px 10px; border: 1px solid var(--line); border-radius: 4px;
  color: var(--ink-soft); background: var(--surface); font-size: 12.5px;
}

.tree-undo-dock { position: sticky; top: 0; z-index: 5; background: var(--paper); }
.tree-undo-dock .pane-undo { margin: 0 0 8px; font-size: 12.5px; }
/* One row, one bar high, always (#799): the offer a group decision leaves sits beside the bar. */
.tree-undo-dock { display: flex; gap: 8px; }
.tree-undo-dock > .pane-undo { flex: 1 1 0; min-width: 0; }
.tree-lane { display: flex; align-items: flex-start; gap: 12px; width: 100%; }
/* The pane has a width that reads well; the table takes all the rest (#1714), so a wider window gives
   its Headline column more room. In a 1280px window the pane is at about 400px, at 1440px about 480px. */
.tree-left { flex: 1 1 0; min-width: 0; box-sizing: border-box; }
.tree-right {
  flex: 0 0 clamp(380px, 50% - 210px, 520px); min-width: 0; position: sticky; top: 8px; max-height: calc(100vh - 120px);
  overflow-y: auto; padding: 10px 12px; border: 1px solid var(--line); border-radius: 4px;
  background: var(--surface); font-size: 12.5px; line-height: 1.5; box-sizing: border-box;
}
.tree-right:empty { display: none; }
@media (max-width: 1100px) {
  .tree-lane { flex-direction: column; }
  .tree-left, .tree-right { flex: 1 1 auto; width: 100%; }
  .tree-right { position: static; max-height: none; }
}
.tree-lane.narrow { flex-direction: column; }
.tree-lane.narrow .tree-left, .tree-lane.narrow .tree-right { flex: 1 1 auto; width: 100%; }
.tree-lane.narrow .tree-right { position: static; max-height: none; }
.tree-region { outline: none; scroll-margin-top: 48px; }
.tree-region:focus, .tree-region:focus-within { outline: 2px solid #4a90e2; outline-offset: 2px; border-radius: 3px; }
.tree-node {
  display: flex; align-items: center; gap: 8px; margin: 2px 0; padding: 5px 8px;
  background: var(--accent-wash); border: 1px solid var(--line); border-radius: 4px;
  font-size: 13px; cursor: pointer;
}
.tree-node.focused { box-shadow: inset 0 0 0 2px #4a90e2; }
.tree-node.thrown-out { background: rgba(140, 128, 117, 0.10); }
.tree-chevron {
  flex: none; width: 16px; text-align: center; color: var(--ink-soft); font-weight: 800;
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  appearance: none; background: none; border: none; padding: 0; cursor: pointer;
}
.tree-check { flex: none; color: var(--good); font-weight: 800; }
.tree-label { font-weight: 700; color: var(--ink); min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.tree-counts {
  margin-left: auto; display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 0 6px;
  color: var(--ink-faint); font-size: 12px; font-variant-numeric: tabular-nums;
}
.tree-counts .count-amber { color: var(--accent); font-weight: 700; }
.tree-counts .count-orange { color: var(--warning-color); font-weight: 700; }
.tree-counts .count-red { color: var(--danger-color); font-weight: 700; }
.tree-flag {
  flex: none; font-size: 10px; font-weight: 800; color: var(--warning-color);
  border: 1px solid var(--warning-color); border-radius: 999px; padding: 0 6px; cursor: help;
}
.tree-sites { margin: 2px 0 6px; overflow-x: auto; }
.site-table { width: 100%; border-collapse: collapse; font-size: 12px; table-layout: fixed; }
.site-table td { overflow: hidden; text-overflow: ellipsis; }
/* A header is never cut (#1137): its column is as wide as the whole label, so there is no ellipsis. */
.site-table th { overflow: visible; text-overflow: clip; }
.mark-cell { max-width: 100%; }
.mark-cell > span { min-width: 0; max-width: 100%; overflow: hidden; text-overflow: ellipsis; }
.site-table th {
  text-align: left; padding: 3px 6px; color: var(--ink-faint); font-size: 10px; font-weight: 700;
  letter-spacing: .02em; text-transform: uppercase; white-space: nowrap; border-bottom: 1px solid var(--line);
  position: sticky; top: 0; background: var(--paper);
}
.site-table td { padding: 4px 6px; border-bottom: 1px solid var(--line-soft); vertical-align: middle; }
.site-row { cursor: pointer; }
.site-row:hover { background: rgba(255, 255, 255, 0.03); }
.site-row.focused { box-shadow: inset 0 0 0 2px #4a90e2; background: rgba(74, 144, 226, 0.08); }
.site-row .col-tick { width: 22px; text-align: center; }
.site-row .col-loc { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11px; white-space: nowrap; }
.site-row .col-headline { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.site-row .col-s1, .site-row .col-s2 { white-space: nowrap; color: var(--ink-soft); }
/* Stage 1 reads whole ("Y medium" wraps rather than clipping to "Y medi..."). */
.site-row .col-s1 { white-space: normal; }
.site-row .col-s2 { max-width: 150px; overflow: hidden; text-overflow: ellipsis; }
/* Markers wrap onto a second line rather than clip: a cut chip ("new si...") reads as a different marker. */
.site-table td.col-markers { white-space: normal; overflow: visible; }
.site-table td.col-markers .mark-cell { display: flex; width: 100%; }
.site-table td.col-markers .mark-cell > span { overflow: visible; text-overflow: clip; white-space: normal; overflow-wrap: break-word; word-break: normal; }
.dec-decided { color: var(--good); font-weight: 700; }
.dec-unresolved { color: var(--ink-faint); }
/* Wraps between words only (#1137); a word is broken only when it is wider than its whole column. */
.site-table td.col-dec { overflow: visible; text-overflow: clip; white-space: normal; overflow-wrap: break-word; word-break: normal; }
.dec-waiting { display: block; font-size: 10px; font-weight: 700; color: var(--warning-color); }
.dec-inherited { display: block; margin-left: 0; font-size: 10px; color: var(--ink-faint); }
/* The review table's cells (#1137): chorale draws the cell, this is what sits in it. A cell wraps
   between words and shows its second line; a word is broken only when wider than its column. */
.site-row .col-dec, .site-row .col-markers, .site-row .col-headline {
  display: block; white-space: normal; overflow: hidden; overflow-wrap: break-word; word-break: normal; line-height: 1.25;
}
.site-row .col-dec .merged-pointer { display: block; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.site-row .col-markers .mark-cell { display: flex; flex-wrap: wrap; gap: 2px 6px; }
.site-row .col-loc, .site-row .col-kind { display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
/* File:line is cut from the LEFT ("...rs/users13.ts:341"), so the file name and the line always show;
   the full path is its hover. The outer box runs right to left so the ellipsis sits at the left end,
   and the text inside is read left to right as written. */
.site-row .col-loc { direction: rtl; text-align: left; }
.site-row .col-loc .site-loc { direction: ltr; unicode-bidi: bidi-override; }
/* The table is never narrower than its columns' minimums (the eight fixed ones, 67px of File:line and
   67px of Headline, whose header needs 64): a narrower box scrolls it sideways inside itself. The
   Rust side sets `--review-min-width` from the widths in use (a dragged column counts at its width). */
/* The review table's side padding (chorale's is 16px a side) is 4px, so a chip or a button has the
   room of its column: the widths are the room a cell needs, not a cell's padding. */
.review-table .col-tick input { margin: 0; }
/* A headline is two lines at most, then an ellipsis (#1714): a deterministic rule's own text is its
   headline and can be a paragraph. The full text is the hover and is in the pane. */
.review-table .col-headline {
  display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2;
}
/* A badge is one line high and stays inside its cell: one that is longer than its column ends in an
   ellipsis, with the whole text on hover. The pane names a carried row's carrier in full. */
.review-table .col-markers .mark-cell > span, .review-table .col-kind .kind-chip, .review-table .col-sev .tree-badge {
  white-space: nowrap; overflow: hidden; text-overflow: ellipsis; max-width: 100%;
}
/* The two questions a badge asks, an outlier's reason and the day a new row came are read whole
   where the column has the room for their words (#1624): up to three lines, broken between words.
   In a narrower column they are one line like the rest. */
.review-table .col-markers { container-type: inline-size; }
.review-table .col-markers .mark-cell > :is(.mark-dup, .mark-fp, .mark-outlier, .mark-new) {
  padding: 1px 3px; letter-spacing: 0; line-height: 1.15; text-align: center;
}
.review-table .col-markers .mark-cell > .mark-new { text-align: left; }
@container (min-width: 74px) {
  .review-table .col-markers .mark-cell > :is(.mark-dup, .mark-fp, .mark-outlier, .mark-new) {
    white-space: normal;
  }
}
.review-table .col-sev, .review-table .col-kind { display: block; }
.review-table .col-sev .tree-badge, .review-table .col-kind .kind-chip { display: inline-block; vertical-align: middle; }
.review-table .col-markers .mark-cell > .mark-fold { flex: none; }
.site-detail-head > [class^="mark-"] { max-width: 100%; overflow: hidden; text-overflow: ellipsis; }
.review-table thead th,
.review-table tr:not(.chorale-group-header) > td { padding-left: 4px !important; padding-right: 4px !important; }
/* Ten rows and more fit the table's own 500px box (#1714): 4px above and below a row, not chorale's 8. */
.review-table tr.site-row > td { padding-top: 4px !important; padding-bottom: 4px !important; }
/* A group header keeps its content on the chevron's line, like the Queue's (#800): chorale sets the
   content `inline-block` with an inline max-width, so the width is bound here with `!important`. What
   does not fit the line wraps inside the node's own box; nothing is clipped. */
.review-table .chorale-group-header-content {
  display: inline-block !important; width: calc(100% - 2.75rem); max-width: none !important; min-width: 0;
  vertical-align: middle; overflow: visible !important; white-space: normal !important;
}
.review-table .chorale-group-header-content .tree-node { flex-wrap: wrap; width: 100%; box-sizing: border-box; min-width: 0; }
/* The name wraps onto a second line (the chevron stays on the first) rather than ending in an ellipsis;
   its full text is its hover either way. */
.review-table .chorale-group-header-content .tree-label {
  flex: 1 1 8em; white-space: normal; overflow: visible; text-overflow: clip; overflow-wrap: break-word;
}
.review-table .chorale-group-header-content .sites-more { display: flex; flex-wrap: wrap; align-items: center; gap: 4px 8px; min-width: 0; }
.review-table .chorale-group-header-content .sites-more button { flex: none; white-space: nowrap; }
/* The review table is drawn at the size of the rest of the cockpit's tables (12px cells, 10px
   upper-case headers), so its default widths fit the lane beside the pane (#1137). A header is never
   cut: its column is as wide as the whole label. */
.review-table table { font-size: 12px; min-width: var(--review-min-width, 666px); }
/* Buttons take the system font, not the body's. Keep the Mac's system font first,
   then the scaled DejaVu fallback ahead of the generic system face, so the Ask
   cell fits on Linux. */
.review-table button {
  font-family: -apple-system, BlinkMacSystemFont, "Camerata Sans Fallback", system-ui, sans-serif;
}
/* A badge or a chip is never followed by an ellipsis drawn by its cell (it read as a stray dot). */
.review-table td { text-overflow: clip !important; }
/* Stage 2 is the one text cell that may end in an ellipsis (its full text is the hover): its own block
   draws it, since the cell no longer does, and it is as wide as its column (not the 150px of the old rule). */
.review-table .col-s2 { display: block; max-width: none; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
/* The Kind column has the room of its longest kind of one word ("Unspecified"). */
.review-table .col-kind { text-overflow: clip; }
.review-table .col-kind .kind-chip { padding: 1px 3px; letter-spacing: .02em; text-align: center; }
.review-table th {
  font-size: 10px; font-weight: 700; letter-spacing: .02em; text-transform: uppercase;
  white-space: nowrap; overflow: visible; text-overflow: clip;
}
.table-widths-bar { margin: 0 0 4px; }
.review-toolbar { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 12px; margin: 0 0 6px; }
.review-tabs, .review-chips, .review-areas { display: flex; flex-wrap: wrap; gap: 4px; }
.review-areas { flex: 1 1 100%; }
.review-tab, .review-chip, .review-area {
  border: 1px solid var(--line); background: transparent; color: var(--ink-soft); border-radius: 999px;
  padding: 2px 10px; font-size: 12px; cursor: pointer; white-space: nowrap;
}
.review-tab:hover, .review-chip:hover, .review-area:hover { border-color: var(--accent); color: var(--ink); }
.review-tab.active, .review-chip.active, .review-area.active { background: var(--accent); border-color: var(--accent); color: #fff; }
.review-area-open, .review-tab-count { font-weight: 700; margin-left: 2px; }
.batch-major { margin: 6px 0; font-size: 12.5px; color: var(--ink); }
.batch-major-count { margin: 2px 0 4px; }
/* The names under the offer lie over the table: the bar stays one line high (#799). */
.tree-kept-offer { position: relative; }
.tree-kept-names {
  position: absolute; top: calc(100% + 2px); left: 0; right: 0; z-index: 6; padding: 6px 10px 8px;
  border: 1px solid #4a90e2; border-radius: 3px; background: var(--paper);
}
.tree-kept-names-buttons { display: flex; gap: 8px; }
.batch-major ul { margin: 4px 0 0; padding-left: 18px; max-height: 30vh; overflow: auto; }
.batch-major li { margin: 0 0 2px; overflow-wrap: anywhere; }
/* The gear at the end of the strip. */
.progress-strip .review-gear { margin-left: auto; }
.review-gear.on { border-color: var(--accent); color: var(--ink); }
.review-strip-empty { justify-content: flex-end; }
.review-search { flex: 1 1 200px; min-width: 160px; max-width: 320px; font-size: 12px; padding: 3px 8px; }
.node-outliers { display: flex; flex-wrap: wrap; align-items: center; gap: 4px 6px; margin: 6px 0; font-size: 12px; }
.node-outliers-label { color: var(--ink-soft); font-weight: 700; }
.node-outliers-more { color: var(--ink-faint); }
.merged-pointer { text-decoration: underline; cursor: pointer; }
.review-order, .review-unread { font-size: 12px; color: var(--ink-soft); }
.review-shown { font-size: 12px; color: var(--ink-faint); white-space: nowrap; }
.chorale-group-header-content .tree-node { display: flex; align-items: center; gap: 10px; min-width: 0; white-space: nowrap; }
.chorale-group-header-content .tree-node .tree-counts { margin-left: auto; }
.tree-badge {
  display: inline-block; font-size: 10.5px; font-weight: 700; border-radius: 4px; padding: 1px 7px;
  border: 1px solid transparent; white-space: nowrap;
}
.tree-badge-red { background: rgba(220, 38, 38, .18); color: #fca5a5; border-color: rgba(220, 38, 38, .5); }
.tree-badge-orange { background: rgba(234, 88, 12, .18); color: #fdba74; border-color: rgba(234, 88, 12, .5); }
.tree-badge-yellow { background: rgba(202, 138, 4, .18); color: #fde68a; border-color: rgba(202, 138, 4, .5); }
.tree-badge-gray, .tree-badge-default { background: rgba(140, 128, 117, .18); color: var(--ink-soft); border-color: var(--line); }
.sites-more { display: flex; align-items: center; gap: 8px; padding: 4px 8px; font-size: 12px; color: var(--ink-soft); }
.sites-loading { padding: 4px 8px; font-size: 12px; color: var(--ink-faint); }
.sites-error { display: flex; align-items: center; gap: 8px; padding: 4px 8px; font-size: 12px; color: var(--danger-color); }
.tree-skel { display: flex; flex-direction: column; gap: 4px; margin: 4px 0; }
.tree-skel-row {
  height: 28px; border-radius: 4px;
  background: linear-gradient(90deg, rgba(140,128,117,.10) 25%, rgba(140,128,117,.22) 50%, rgba(140,128,117,.10) 75%);
  background-size: 200% 100%; animation: tree-shimmer 1.4s infinite linear;
}
@keyframes tree-shimmer { from { background-position: 200% 0; } to { background-position: -200% 0; } }
.tree-keys { margin-top: 8px; }
/* The hint keeps the height of the tallest text it can show (#1550): every text shares one grid
   cell, unseen, so nothing below moves when a press takes the focus and the text changes. */
.keys-hint { display: grid; flex: 1 1 100%; min-width: 0; }
.keys-hint > span { grid-area: 1 / 1; min-width: 0; }
.keys-hint-room { visibility: hidden; pointer-events: none; }
.keys-hint-room.armed { font-weight: 700; }
.keys-hint-room::before { content: attr(data-text); }

/* ── The escalation queue (review UI spec section 6) ───────────────────────────────────────── */
.review-queue-lane { display: flex; align-items: flex-start; gap: 12px; width: 100%; }
.review-queue-left { flex: 0 0 64%; min-width: 0; box-sizing: border-box; }
.review-queue-right {
  flex: 1 1 0; min-width: 0; position: sticky; top: 8px; max-height: calc(100vh - 120px);
  overflow-y: auto; padding: 10px 12px; border: 1px solid var(--line); border-radius: 4px;
  background: var(--surface); font-size: 12.5px; line-height: 1.5; box-sizing: border-box;
}
.review-queue-right:empty { display: none; }
@media (max-width: 1100px) {
  .review-queue-lane { flex-direction: column; }
  .review-queue-left, .review-queue-right { flex: 1 1 auto; width: 100%; }
  /* Narrow, the detail does not sit under fifty rows: it comes first and stays pinned to the top
     while the table scrolls under it (its own scrollbar when it is taller than the share). */
  .review-queue-right { order: -1; position: sticky; top: 0; z-index: 2; max-height: 46vh; }
  /* A form open in the detail is written in the room it needs: unpinned and uncapped, since a
     pinned pane taller than the window has a bottom nobody can scroll to. */
  .review-queue-right:has(.site-detail-form) { position: static; max-height: none; }
}
.review-queue-head { margin: 0 0 8px; }
.review-queue-title { display: flex; align-items: center; flex-wrap: wrap; gap: 10px; }
.review-queue-budget { color: var(--ink-soft); font-size: 12.5px; }
.review-queue-counts, .review-queue-needed { margin: 3px 0; font-size: 12.5px; color: var(--ink-soft); }
.review-queue-needed { color: var(--ink-faint); }
.review-queue-fp { display: flex; align-items: center; gap: 8px; margin: 3px 0; font-size: 12.5px; color: var(--ink-soft); }
.review-queue-fp .btn-edit-sm[aria-pressed="true"] { border-color: #a78bfa; color: #c4b5fd; }
.review-queue-fp .review-queue-dup-together[aria-pressed="true"] { border-color: #5eead4; color: #99f6e4; }
.site-detail-fp-reasons { margin: 0; padding-left: 16px; }
.site-detail-fp-reasons li { margin: 0 0 2px; }
/* #762: the Framework references block (text only) and its disclaimer. */
.framework-refs-list { margin: 0; padding: 0; list-style: none; }
.framework-refs-item { margin: 0 0 2px; overflow-wrap: anywhere; }
.framework-refs-note { margin: 4px 0 8px; font-size: 12.5px; color: var(--ink-soft); line-height: 1.5; }
.framework-refs-unreadable { margin: 4px 0 8px; font-size: 12.5px; color: var(--ink-soft); }
.site-detail-fp-label { font-weight: 700; color: #c4b5fd; }
.review-queue-toast {
  display: flex; align-items: center; gap: 10px; margin: 6px 0 10px; padding: 8px 10px;
  border: 1px solid var(--accent); border-radius: 4px; background: var(--accent-wash);
}
.review-queue-toast-msg { flex: 1 1 auto; min-width: 0; font-size: 13px; color: var(--ink); }
.review-queue-below { margin-top: 4px; }
.queue-region { outline: none; }
.queue-region:focus, .queue-region:focus-within { outline: 2px solid #4a90e2; outline-offset: 2px; border-radius: 3px; }
.queue-table .col-rank { text-align: right; color: var(--ink-faint); font-variant-numeric: tabular-nums; }
.queue-table td.col-reason { white-space: normal; overflow-wrap: anywhere; }
/* A chip in the Reason cell wraps between its words ("Possible false positive") rather than being cut. */
.queue-table td.col-reason > span[class^="mark-"] { white-space: normal; max-width: 100%; }
/* Decision and File:line are cells again here (the shared `.site-row .col-dec` makes a block of them,
   which put the Decision at the top of its row): the same middle as every other cell. */
.queue-table td.col-dec, .queue-table td.col-loc { display: table-cell; vertical-align: middle; line-height: 1.25; }
.queue-table th { padding-left: 4px; padding-right: 4px; }
.queue-table td { padding-left: 4px; padding-right: 4px; }
.queue-table .tree-badge { padding: 1px 5px; }
.queue-table td.col-node { white-space: nowrap; }
.queue-table th.col-need { letter-spacing: 0; }
/* Stage 1 wraps rather than clips ("Y medi..." reads as a different value); the Stage 2 why gives
   up the room instead, ellipsized at a width, its full text in the cell's title. */
.queue-table .site-row .col-s1, .queue-table td.col-s1 { white-space: normal; }
.queue-table td.col-why {
  color: var(--ink-soft); white-space: nowrap; max-width: 200px; overflow: hidden; text-overflow: ellipsis;
}
.queue-table .col-need { text-align: center; }
.queue-table th.col-need { text-align: center; }
.queue-node-link { color: var(--ink); text-decoration: underline dotted; }
.queue-row.row-over td:first-child { box-shadow: inset 0 -2px 0 var(--danger-color); }
.queue-row.row-candidate { opacity: .9; }
.queue-line td {
  padding: 5px 8px; text-align: center; background: var(--accent-wash); color: var(--accent);
  border-top: 2px solid var(--accent); border-bottom: 2px solid var(--accent);
  font-size: 11.5px; font-weight: 800; letter-spacing: .03em;
}
.queue-over-band td {
  padding: 4px 8px; font-size: 11.5px; color: var(--ink-soft); background: rgba(220, 38, 38, 0.06);
  border-bottom: 1px dashed var(--danger-color); white-space: normal; overflow-wrap: anywhere;
}
.queue-below-heading td {
  padding: 5px 8px; text-align: center; font-size: 11.5px; font-weight: 700; color: var(--accent);
  border-top: 1px dashed var(--accent); border-bottom: 1px solid var(--line); background: transparent;
}
/* The rows escalated for a doubt alone follow every urgent row under their own heading. */
.queue-doubt-heading td {
  padding: 4px 8px; font-size: 11.5px; color: var(--ink-soft); background: transparent;
  border-top: 1px dashed var(--line); border-bottom: 1px dashed var(--line); white-space: normal;
}

/* ── The Engine Check lane (review UI spec section 7) ──────────────────────────────────────── */
.engine-lane { width: 100%; }
.engine-head { margin: 0 0 8px; }
.engine-title { display: flex; align-items: center; flex-wrap: wrap; gap: 10px; }
.engine-sub { color: var(--ink-faint); font-size: 12px; }
.engine-sample, .engine-alloc, .engine-rates { margin: 3px 0; font-size: 12.5px; color: var(--ink-soft); }
.engine-note { color: var(--ink-faint); }
.engine-cat { cursor: help; margin-right: 6px; }
.engine-progress { font-weight: 700; color: var(--ink); }
.engine-done { display: flex; align-items: center; gap: 10px; margin: 4px 0; }
.engine-done-msg { font-size: 12.5px; color: var(--good); font-weight: 700; }
.engine-off { display: flex; align-items: center; gap: 10px; margin: 6px 0; }
.engine-region { outline: none; }
.engine-region:focus, .engine-region:focus-within { outline: 2px solid #4a90e2; outline-offset: 2px; border-radius: 3px; }
.engine-card { display: flex; flex-direction: column; gap: 8px; margin-top: 8px; }
.engine-card-nav { display: flex; align-items: center; gap: 10px; }
.engine-card-pos { font-weight: 700; font-size: 13px; color: var(--ink); }
.engine-card-keys { margin-left: auto; display: flex; gap: 6px; }
.engine-question {
  display: flex; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap;
  padding: 8px 12px; border: 1px solid var(--line); border-radius: 4px; background: var(--accent-wash);
}
.engine-q { font-weight: 700; font-size: 14px; color: var(--ink); }
.engine-answers { display: flex; gap: 8px; }
.engine-state {
  display: flex; align-items: center; flex-wrap: wrap; gap: 8px; padding: 6px 10px;
  border: 1px solid var(--line); border-radius: 4px; font-size: 12.5px; color: var(--ink-soft);
}
.engine-state.held { border-color: var(--danger-color); background: rgba(220, 38, 38, 0.08); color: var(--ink); }
.engine-state.yes, .engine-state.corrected { border-color: var(--good); }
.engine-state-text { flex: 1 1 auto; min-width: 0; }
.engine-fix-summary {
  display: flex; align-items: center; flex-wrap: wrap; gap: 6px 10px; padding: 5px 10px;
  border-left: 3px solid var(--good); font-size: 12.5px; color: var(--ink);
}
.engine-fix-line { min-width: 0; overflow-wrap: anywhere; }
.engine-panels { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }
@media (max-width: 1100px) { .engine-panels { grid-template-columns: 1fr; } }
.engine-panel {
  min-width: 0; padding: 10px 12px; border: 1px solid var(--line); border-radius: 4px;
  background: var(--surface); font-size: 12.5px; line-height: 1.5; box-sizing: border-box;
}
.engine-panel-head {
  margin: 0 0 6px; font-size: 10.5px; font-weight: 700; letter-spacing: .05em;
  text-transform: uppercase; color: var(--ink-faint);
}
.engine-line { display: flex; align-items: center; flex-wrap: wrap; gap: 6px; }
.engine-headline { margin: 4px 0; font-weight: 700; color: var(--ink); overflow-wrap: anywhere; }
.engine-facts { display: grid; grid-template-columns: max-content 1fr; gap: 3px 12px; margin: 0; }
.engine-facts dt { color: var(--ink-faint); }
.engine-facts dd { margin: 0; overflow-wrap: anywhere; }
.engine-quote { color: var(--ink-soft); }
.engine-wrong { padding: 8px 12px; border: 1px solid var(--accent); border-radius: 4px; background: var(--surface); }
.engine-wrong-list { list-style: none; margin: 4px 0 8px; padding: 0; display: grid; gap: 2px; }
.engine-wrong-item { border-radius: 4px; }
.engine-wrong-item.highlighted { background: rgba(74, 144, 226, 0.12); box-shadow: inset 0 0 0 2px #4a90e2; }
.engine-wrong-btn {
  display: flex; align-items: center; gap: 10px; width: 100%; text-align: left; padding: 5px 8px;
  background: none; border: none; color: var(--ink); font-size: 13px; cursor: pointer;
}
.engine-wrong-digit { width: 14px; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-weight: 800; color: var(--accent); }
.engine-correction { display: flex; flex-direction: column; gap: 6px; }
.engine-field { display: flex; flex-direction: column; gap: 3px; font-size: 12px; color: var(--ink-soft); }
.engine-corrected-note { margin: 0; font-size: 12px; color: var(--ink-faint); }

.node-head { display: flex; flex-direction: column; gap: 6px; }
.node-crumb { font-size: 11px; color: var(--ink-faint); overflow-wrap: anywhere; }
.node-title { margin: 0; font-size: 14px; font-weight: 800; color: var(--ink); }
.node-summary-head { display: flex; align-items: center; gap: 8px; font-size: 11px; color: var(--ink-faint); text-transform: uppercase; letter-spacing: .05em; }
.node-summary { margin: 0; color: var(--ink); white-space: pre-wrap; overflow-wrap: anywhere; }
.node-summary-none { margin: 0; color: var(--ink-faint); }
.node-stale-note { margin: 0; padding-left: 8px; border-left: 3px solid var(--line); color: var(--ink-soft); font-size: 12px; overflow-wrap: anywhere; }
.node-flags { display: flex; flex-wrap: wrap; gap: 4px; }
.node-actions { display: flex; flex-wrap: wrap; gap: 6px; align-items: center; }
.node-actions-note { flex: 1 1 100%; font-size: 11px; color: var(--ink-faint); }
.node-facts { display: flex; flex-wrap: wrap; gap: 4px 14px; font-size: 12px; color: var(--ink-soft); font-variant-numeric: tabular-nums; }
.node-decision { font-size: 12px; color: var(--ink-soft); }
.batch-sentence { margin: 2px 0 4px; font-size: 12.5px; color: var(--ink); }
.batch-read { margin: 2px 0 4px; font-size: 12px; color: var(--ink-faint); }
.batch-error { margin: 2px 0 4px; font-size: 12px; color: var(--danger-color); }
.summary-input { width: 100%; min-height: 110px; resize: vertical; font-family: inherit; }
.site-pane-head { display: flex; align-items: center; flex-wrap: wrap; gap: 6px; }
.site-pane-line { margin: 4px 0; font-size: 12.5px; }
.site-pane-label { color: var(--ink-faint); margin-right: 6px; }
.site-pane-code { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11.5px; }
.site-pane-note { margin: 8px 0 0; font-size: 11px; color: var(--ink-faint); }

.export-blocked {
  margin: 10px 0; padding: 10px 12px; border: 1px solid var(--danger-color); border-radius: 6px;
  background: rgba(220, 38, 38, 0.08);
}
.export-blocked { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
.export-blocked-head { flex: 1 1 100%; margin: 0 0 2px; font-weight: 700; color: var(--ink); }
.gate-rows { display: flex; flex-direction: column; gap: 4px; }
.gate-row {
  display: grid; grid-template-columns: 56px minmax(240px, 2fr) 90px 3fr auto;
  align-items: center; gap: 10px; font-size: 12.5px; padding: 3px 0;
  border-bottom: 1px dotted var(--line);
}
.gate-row:last-child { border-bottom: none; }
.gate-word { color: var(--danger-color); font-weight: 700; }
.gate-place { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11.5px; overflow-wrap: anywhere; }
.gate-rule { color: var(--ink-soft); }
.gate-reason { color: var(--ink-soft); overflow-wrap: anywhere; }
@media (max-width: 1100px) {
  /* Two lines to a row: the word, the place, the rule and the door, then the reason under them. */
  .gate-row { grid-template-columns: 56px 1fr 90px auto; row-gap: 2px; }
  .gate-word { grid-row: 1; grid-column: 1; }
  .gate-place { grid-row: 1; grid-column: 2; }
  .gate-rule { grid-row: 1; grid-column: 3; }
  .gate-row button { grid-row: 1; grid-column: 4; }
  .gate-reason { grid-row: 2; grid-column: 2 / 4; }
}
.export-clear { margin: 10px 0; }
/* The held work tree under the export-blocked line (#613): Area, Fix, Rule group, place, rows. */
.export-incomplete {
  margin: 8px 0; padding: 8px 12px; border: 1px solid var(--danger-color); border-radius: 6px;
  background: rgba(220, 38, 38, 0.08); color: var(--ink); font-weight: 600; font-size: 13px;
}
.held-work-tree { margin: 6px 0 10px; }
.export-incomplete-head { margin: 0 0 4px; }
.export-incomplete-reasons { margin: 0; padding-left: 18px; font-weight: 500; }
.export-incomplete-reason { margin: 2px 0; }
/* The warning about texts that sound like a certificate, its window, and the answer of a refused
   export: each can be long, so each scrolls inside its own box. */
.export-words, .export-refusal {
  margin: 8px 0; padding: 8px 12px; border: 1px solid var(--line); border-radius: 6px;
  color: var(--ink); font-size: 13px;
}
.export-refusal { border-color: var(--danger-color); background: rgba(220, 38, 38, 0.08); }
.export-words-head, .export-refusal-head { margin: 0 0 6px; font-weight: 600; }
.export-words-window { max-width: 760px; }
.export-words-list { margin: 0 0 12px; padding: 0; list-style: none; }
.export-words .export-words-list { max-height: 320px; overflow-y: auto; }
.export-words-item { padding: 10px 0; border-top: 1px solid var(--line); }
.export-words-place { margin: 0; font-weight: 600; font-size: 13px; overflow-wrap: anywhere; }
.export-words-where { font-weight: 400; color: var(--ink-soft); }
.export-words-text {
  margin: 4px 0 8px; font-size: 13.5px; line-height: 1.55; white-space: pre-wrap;
  overflow-wrap: anywhere;
}
.export-words-input { margin: 4px 0 8px; box-sizing: border-box; }
.export-words-error { color: var(--danger-color); font-size: 13px; }
.export-refusal-text {
  margin: 0; max-height: 320px; overflow-y: auto; white-space: pre-wrap; overflow-wrap: anywhere;
  font-family: inherit;
}
.held-work-unread { margin: 6px 0; color: var(--ink-soft); font-size: 12.5px; }
.held-work-fold { font-weight: 600; }
.held-tree-level { list-style: none; margin: 0; padding: 0 0 0 18px; }
.held-tree-top { padding-left: 0; margin-top: 6px; }
.held-tree-node {
  display: flex; flex-wrap: wrap; align-items: baseline; gap: 6px;
  padding: 3px 0; font-size: 12.5px; color: var(--ink);
}
.held-tree-node > .held-tree-level { flex: 1 1 100%; }
.held-tree-toggle { min-width: 22px; padding: 0 4px; line-height: 1.3; }
.held-tree-level-name { color: var(--ink-soft); font-size: 11.5px; }
.held-tree-label { font-weight: 600; }
.held-tree-area > .held-tree-label { font-size: 13.5px; }
.held-tree-count { color: var(--ink-soft); font-variant-numeric: tabular-nums; }
.held-tree-count::before { content: "("; }
.held-tree-count::after { content: ")"; }
.held-tree-also { color: var(--ink-soft); font-style: italic; }
.held-tree-reason { color: var(--ink-soft); flex: 1 1 240px; }
.held-tree-row { border-bottom: 1px dotted var(--line); }
.held-tree-fix > .held-tree-label { color: var(--accent); }
.held-tree-fix { border-left: 2px solid var(--line); padding-left: 6px; }
.held-tree-rule-group > .held-tree-label { font-weight: 500; }
.held-tree-rule-group { border-left: 1px dotted var(--line); padding-left: 6px; }
.held-tree-place > .held-tree-label { font-family: var(--mono, ui-monospace, monospace); font-weight: 500; }
.held-tree-open-fix, .held-tree-go { margin-left: 4px; }

/* The site detail (review UI spec section 8): the pane a focused site opens in every lane. */
.site-detail-page { max-width: 760px; margin: 12px auto; padding: 0 16px; }
.site-detail { display: flex; flex-direction: column; gap: 4px; font-size: 12.5px; min-width: 0; }
.site-detail-head { display: flex; align-items: center; flex-wrap: wrap; gap: 6px; }
.site-detail-head .pane-pos { margin-left: auto; }
.site-detail-doors { display: inline-flex; gap: 4px; }
.site-detail-crumb {
  display: flex; flex-wrap: wrap; justify-content: space-between; gap: 2px 12px;
  font-size: 11px; color: var(--ink-faint); overflow-wrap: anywhere;
}
.site-detail-level { color: var(--ink-soft); }
.site-detail-held, .site-detail-held-kept {
  margin: 4px 0; padding: 4px 8px; border: 1px solid var(--danger-color); border-radius: 4px;
  background: rgba(220, 38, 38, 0.08); color: var(--danger-color); font-weight: 700;
}
.site-detail-notice {
  margin: 4px 0; padding: 4px 8px; border-left: 3px solid var(--good); color: var(--ink-soft);
  overflow-wrap: anywhere;
}
.site-detail-notice.warn { border-left-color: var(--warning-color); color: var(--warning-color); font-weight: 600; }
.site-detail-undo { margin: 4px 0; }
/* #799: the undo bar's slot is always in the pane, one bar high, so the bar's arrival and its
   leaving after a round trip move nothing under the pointer. Long words are cut, never wrapped. */
.site-detail-undo-slot { flex: none; margin: 4px 0; }
.site-detail-undo-slot > .pane-undo { margin: 0; }
.site-detail-undo-slot .pane-undo-msg, .tree-undo-dock .pane-undo-msg {
  white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
}
.site-detail-undo-slot .pane-undo button, .tree-undo-dock .pane-undo button { flex: none; white-space: nowrap; }
/* A line that left on a reload keeps its room, unseen and unpressable, until the pane moves to
   another site (#799). Its words are drawn from an attribute so no reader and no copy finds them. */
.pane-kept { visibility: hidden; pointer-events: none; }
.pane-kept[data-label]::before, .pane-kept [data-label]::before { content: attr(data-label); }
.site-detail-decision-cell { display: grid; flex: 1 1 12em; min-width: 0; }
.site-detail-decision-now {
  grid-area: 1 / 1; display: flex; flex-wrap: wrap; align-items: baseline; gap: 2px 8px; min-width: 0;
}
.site-detail-line {
  display: flex; flex-wrap: wrap; align-items: baseline; gap: 2px 8px; margin: 2px 0;
}
.site-detail-label { flex: none; width: 104px; color: var(--ink-faint); }
.site-detail-value { flex: 1 1 200px; min-width: 0; overflow-wrap: anywhere; color: var(--ink); }
.site-detail-multi .site-detail-value { white-space: pre-wrap; }
.site-detail-note { color: var(--ink-soft); font-size: 11.5px; }
.site-detail-edit { flex: none; margin-left: auto; padding: 1px 8px; font-size: 11px; }
.site-detail-meta {
  display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 2px 14px; margin: 2px 0;
}
/* Beside the table in a small window the pane is about 400px (#1714): one fact a line, so no name is
   broken inside a word. */
@media (min-width: 1101px) and (max-width: 1320px) {
  .tree-right .site-detail-meta { grid-template-columns: minmax(0, 1fr); }
}
.site-detail-item { display: flex; flex-wrap: nowrap; align-items: baseline; gap: 6px; min-width: 0; }
.site-detail-item .site-detail-label { width: auto; flex: none; }
.site-detail-item .site-detail-value { flex: 0 1 auto; }
.site-detail-item .site-detail-edit { margin-left: 0; }
.site-detail-stale, .site-detail-stale-kept {
  display: flex; flex-wrap: wrap; align-items: baseline; gap: 4px 8px; margin: 0 0 4px 112px;
  padding-left: 8px; border-left: 3px solid var(--line); color: var(--ink-soft);
}
.site-detail-stale-text { overflow-wrap: anywhere; }
.site-detail-line-action { padding: 1px 8px; font-size: 11px; }
.dec-stale { color: var(--warning-color); font-weight: 700; }
.site-detail-chord { margin: 6px 0 0; padding: 4px 8px; border: 1px dashed var(--accent); color: var(--ink); }
.site-detail-actions { margin-top: 6px; }
.site-detail-form { margin: 6px 0; }
.site-detail-input { width: 100%; box-sizing: border-box; font-family: inherit; }
.site-detail-error { margin: 4px 0; }
.site-detail-grid {
  display: grid; grid-template-columns: 76px minmax(0, 1fr); gap: 4px 8px; align-items: center; margin: 4px 0;
}
.site-detail-grid > label { color: var(--ink-faint); }
.site-detail-grid .addressee-input { width: 100%; box-sizing: border-box; }
.site-detail-line-load { display: flex; gap: 6px; align-items: center; }
.site-detail-line-load .addressee-input { flex: 1 1 auto; }
.site-detail-snippet { margin: 2px 0 6px; }
.site-detail-snippet-note { margin: 2px 0 6px; color: var(--ink-faint); }
.site-detail-snippet-note.warn { color: var(--warning-color); }
.site-detail-candidates {
  list-style: none; margin: 4px 0; padding: 0; max-height: 220px; overflow-y: auto;
  border: 1px solid var(--line); border-radius: 4px;
}
.site-detail-candidate, .site-detail-candidate-none {
  display: flex; align-items: center; flex-wrap: wrap; gap: 4px 10px; padding: 4px 8px;
  border-bottom: 1px solid var(--line-soft); cursor: pointer;
}
.site-detail-candidate:last-child { border-bottom: none; }
.site-detail-candidate:hover { background: rgba(255, 255, 255, 0.04); }
.site-detail-candidate.picked { background: var(--accent-wash); box-shadow: inset 3px 0 0 var(--accent); }
.site-detail-candidate-rule { color: var(--ink-soft); }
.site-detail-candidate-none { color: var(--ink-faint); cursor: default; }
.site-detail-candidate-more { margin: 0 0 6px; color: var(--ink-faint); }
/* Settings, This project, Limits (#673): four view buttons, then one panel of rows. */
.limits-views { display: flex; gap: 18px; margin: 4px 0 14px; border-bottom: 1px solid var(--line, rgba(0,0,0,.12)); }
.limits-view-btn { background: none; border: none; padding: 6px 0; font: inherit; color: var(--ink-soft, inherit); cursor: pointer; border-bottom: 2px solid transparent; margin-bottom: -1px; }
.limits-view-btn.selected { color: var(--ink, inherit); border-bottom-color: var(--accent); }
.limits-rows { display: flex; flex-direction: column; gap: 10px; }
.limit-row { display: flex; flex-direction: column; gap: 2px; }
.limit-line { display: flex; align-items: center; gap: 10px; }
.limit-name { min-width: 170px; font-size: 13px; }
.limit-input { width: 120px; }
.limit-input.invalid { border-color: #c0392b; }
.limit-unit, .limit-default { font-size: 12px; color: var(--ink-soft, inherit); }
.limit-help { margin: 0 0 0 180px; font-size: 12px; color: var(--ink-soft, inherit); }
.limit-error { margin: 0 0 0 180px; font-size: 12px; color: #c0392b; }
.limits-subhead { margin-top: 14px; font-weight: 600; }
.limits-refused { color: #c0392b; font-size: 13px; }
.limits-actions { display: flex; gap: 10px; margin-top: 14px; }
.limits-confirm { margin-top: 10px; display: flex; align-items: center; gap: 10px; }
.limits-confirm p { margin: 0; }

/* The bar over a resizable table with a kept width per view (#1137): the "Reset widths" control. */
.table-widths-bar { display: flex; justify-content: flex-end; margin: 0 0 4px; }
.table-widths-reset[disabled] { opacity: .45; cursor: default; }
.tree-jump-back { margin: 0 0 8px; align-self: flex-start; }
"#;

#[cfg(test)]
mod tests {
    use super::GLOBAL_CSS;

    /// The declarations of the rule that starts a line with `selector`.
    fn rule(selector: &str) -> &'static str {
        GLOBAL_CSS
            .split_once(&format!("\n{selector} {{"))
            .and_then(|(_, rest)| rest.split_once('}'))
            .map(|(rule, _)| rule)
            .unwrap_or_else(|| panic!("no rule for {selector}"))
    }

    /// The pixels after `name:` in `rule`.
    fn px(rule: &str, name: &str) -> u32 {
        rule.split(';')
            .find_map(|d| d.trim().strip_prefix(name)?.strip_prefix(':'))
            .and_then(|v| v.trim().strip_suffix("px")?.parse().ok())
            .unwrap_or_else(|| panic!("no {name} in {rule}"))
    }

    /// Every page that scrolls ends with more room than the two floating buttons take, so nothing
    /// at its very end stays under them.
    #[test]
    fn a_page_ends_with_room_for_the_floating_buttons() {
        for button in [".chat-fab", ".term-fab"] {
            let button = rule(button);
            let reach = px(button, "bottom") + px(button, "height");
            for page in [
                ".onboard",
                ".govdev-main",
                ".docs-body",
                ".design-author-pane",
            ] {
                let padding = rule(page)
                    .split_once("padding:")
                    .and_then(|(_, rest)| rest.split_once(';'))
                    .map(|(value, _)| value.trim())
                    .unwrap_or_else(|| panic!("{page} has no padding"));
                let end: u32 = padding
                    .split_whitespace()
                    .nth(2)
                    .and_then(|v| v.strip_suffix("px")?.parse().ok())
                    .unwrap_or_else(|| panic!("{page} names no room at its end: {padding}"));
                assert!(
                    end > reach,
                    "{page} ends with {end}px, the button takes {reach}px"
                );
            }
        }
    }

    /// The search over the saved inspections has a width of its own, wide enough for its hint.
    #[test]
    fn the_search_over_the_saved_inspections_has_a_width_of_its_own() {
        let search = rule(".history-search");
        assert!(search.contains("min-width: min(320px, 100%)"), "{search}");
        assert!(rule(".history-controls").contains("flex-wrap: wrap"));
    }
}
