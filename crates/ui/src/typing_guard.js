(function () {
  // Keeps every letter a person types. A text field shows the value the app holds, and the app
  // redraws it a moment after each key. When the next key comes before that redraw, the redraw
  // brings an older text and the newer letters are gone. So a redraw that only brings back a text
  // the person has already typed past is left out. Every other write of the app goes through.
  if (window.__camerataTypingGuard) return;
  window.__camerataTypingGuard = true;

  // An older text is one of these for this long, and until three frames were drawn.
  var OLD_AFTER_MS = 2000;
  var typed = new WeakMap(); // field -> { texts: [{ text, at, drawn }], sent }, oldest first
  var redrawing = 0;
  var compared = null; // the field a redraw has just read and not written: it shows the app's text

  // A redraw found its text in the field already. Several redraws can be on their way, so only the
  // texts up to that one are over: a later redraw can still bring one of the texts after it.
  function caughtUp() {
    var field = compared;
    compared = null;
    var seen = field && typed.get(field);
    if (!seen) return;
    var shown = own(field).get.call(field);
    var at = seen.texts.findIndex(function (e) { return e.text === shown; });
    if (at >= 0) seen.texts.splice(0, at + 1);
    if (at < 0 || !seen.texts.length) typed.delete(field);
  }

  function countFrames(entry, left) {
    if (left === 0) { entry.drawn = true; return; }
    requestAnimationFrame(function () { countFrames(entry, left - 1); });
  }

  function isTypedInto(node) {
    if (node instanceof HTMLTextAreaElement) return true;
    return node instanceof HTMLInputElement &&
      ['checkbox', 'radio', 'file', 'button', 'submit'].indexOf(node.type) < 0;
  }

  function isOlderText(field, text) {
    var seen = typed.get(field);
    if (!seen) return false;
    var now = Date.now();
    seen.texts = seen.texts.filter(function (e) { return !e.drawn || now - e.at < OLD_AFTER_MS; });
    // The field was emptied after Enter or a press: that is the app's own doing. Any other older
    // text can still be a late redraw, also after a press.
    if (text === '' && seen.sent) return false;
    for (var i = 0; i < seen.texts.length - 1; i++) {
      if (seen.texts[i].text === text) {
        seen.texts.splice(0, i + 1);
        return true;
      }
    }
    return false;
  }

  var values = [HTMLInputElement.prototype, HTMLTextAreaElement.prototype].map(function (proto) {
    return { proto: proto, own: Object.getOwnPropertyDescriptor(proto, 'value') };
  });
  // The browser's own `value` of this kind of field.
  function own(field) {
    return values[field instanceof HTMLTextAreaElement ? 1 : 0].own;
  }

  values.forEach(function (kind) {
    var proto = kind.proto;
    var own = kind.own;
    Object.defineProperty(proto, 'value', {
      configurable: true,
      enumerable: own.enumerable,
      get: function () {
        if (redrawing) { caughtUp(); compared = this; }
        return own.get.call(this);
      },
      set: function (text) {
        if (redrawing) {
          compared = null;
          if (isOlderText(this, String(text))) return;
          typed.delete(this);
        }
        own.set.call(this, text);
      },
    });
  });

  document.addEventListener('input', function (e) {
    if (!isTypedInto(e.target)) return;
    var seen = typed.get(e.target) || { texts: [], sent: false };
    var entry = { text: e.target.value, at: Date.now(), drawn: false };
    seen.sent = false;
    seen.texts.push(entry);
    typed.set(e.target, seen);
    countFrames(entry, 3);
  }, true);

  function mark() {
    var seen = typed.get(document.activeElement);
    if (seen) seen.sent = true;
  }
  document.addEventListener('keydown', function (e) { if (e.key === 'Enter') mark(); }, true);
  document.addEventListener('pointerdown', mark, true);
  // Nobody types in a field that has lost the focus: whatever the app writes there is its own.
  document.addEventListener('focusout', function (e) { typed.delete(e.target); }, true);

  // The page's script makes `window.interpreter` after this one ran. All redraws go through its
  // `run_from_bytes`.
  var interpreter;
  Object.defineProperty(window, 'interpreter', {
    configurable: true,
    get: function () { return interpreter; },
    set: function (made) {
      interpreter = made;
      if (!made || typeof made.run_from_bytes !== 'function') return;
      var run = made.run_from_bytes;
      made.run_from_bytes = function () {
        redrawing++;
        try { return run.apply(this, arguments); } finally { caughtUp(); redrawing--; }
      };
    },
  });
})();
