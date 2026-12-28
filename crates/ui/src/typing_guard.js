(function () {
  // Keeps every letter a person types. A text field shows the value the app holds, and the app
  // redraws it a moment after each key. When the next key comes before that redraw, the redraw
  // brings an older text and the newer letters are gone. So a redraw that only brings back a text
  // the person has already typed past is left out. Every other write of the app goes through.
  if (window.__camerataTypingGuard) return;
  window.__camerataTypingGuard = true;

  // An older text is one of these for this long, and until three frames were drawn.
  var OLD_AFTER_MS = 2000;
  // field -> { texts: [{ text, at, drawn }], sent }, oldest first. It starts with the text the field
  // held before the first key: a late redraw can bring that one too.
  var typed = new WeakMap();
  var held = new WeakMap(); // field -> the text it held when it was last looked at
  var redrawing = 0;
  var compared = null; // the field a redraw has just read and not written: it shows the app's text

  // A redraw found its text in the field already. Only the texts before that one are over: several
  // redraws can be on their way, one text can come in more than one of them, and a later redraw can
  // still bring one of the texts after it.
  function caughtUp() {
    var field = compared;
    compared = null;
    var seen = field && typed.get(field);
    if (!seen) return;
    var shown = own(field).get.call(field);
    var at = seen.texts.findIndex(function (e) { return e.text === shown; });
    if (at >= 0) seen.texts.splice(0, at);
    else typed.delete(field);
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
    // The field was emptied after Enter, Escape or a press: that is the app's own doing. Any other older
    // text can still be a late redraw, also after a press.
    if (text === '' && seen.sent) return false;
    for (var i = 0; i < seen.texts.length - 1; i++) {
      if (seen.texts[i].text === text) {
        seen.texts.splice(0, i);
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
        held.set(this, own.get.call(this));
      },
    });
  });

  function add(seen, text) {
    var entry = { text: text, at: Date.now(), drawn: false };
    seen.texts.push(entry);
    countFrames(entry, 3);
  }
  document.addEventListener('focusin', function (e) {
    if (isTypedInto(e.target)) held.set(e.target, own(e.target).get.call(e.target));
  }, true);
  document.addEventListener('input', function (e) {
    var field = e.target;
    if (!isTypedInto(field)) return;
    var seen = typed.get(field);
    if (!seen) {
      seen = { texts: [], sent: false };
      typed.set(field, seen);
      if (held.has(field)) add(seen, held.get(field));
    }
    seen.sent = false;
    var text = own(field).get.call(field);
    add(seen, text);
    held.set(field, text);
  }, true);

  function mark() {
    var seen = typed.get(document.activeElement);
    if (seen) seen.sent = true;
  }
  document.addEventListener('keydown', function (e) {
    if (e.key === 'Enter' || e.key === 'Escape') mark();
  }, true);
  document.addEventListener('pointerdown', mark, true);

  // The desktop window hands the page one key at a time and waits until the page is done with it. A
  // press of the mouse doesn't wait, so on a busy page it overtakes the keys pressed before it: they
  // arrive at the button that was pressed, and the text the person deleted is still in the field.
  // Every event says when it happened, so such a key is given to the field it was meant for. A key may
  // get lost, but the field never shows a text nobody typed: the first key that can't be given to the
  // field ends this until the next press, because the keys after it would land in the wrong place.
  var left = null; // the field that had the focus at the last press outside it, and the time
  document.addEventListener('pointerdown', function (e) {
    var field = document.activeElement;
    if (isTypedInto(field) && field !== e.target) left = { field: field, at: e.timeStamp };
  }, true);
  document.addEventListener('keydown', function (e) {
    if (!left || e.timeStamp >= left.at || e.target === left.field) return;
    var field = left.field;
    if (!field.isConnected || field.disabled || field.readOnly) return;
    var act = editOf(e);
    if (!act) {
      if (!ALONE_NOTHING.includes(e.key)) left = null;
      return;
    }
    e.preventDefault();
    e.stopImmediatePropagation();
    var pressed = document.activeElement;
    field.focus({ preventScroll: true });
    act(field);
    if (pressed && pressed !== document.body) pressed.focus({ preventScroll: true });
    else field.blur();
  }, true);

  // Keys that do nothing alone: they are pressed ahead of the key they change.
  var ALONE_NOTHING = ['Shift', 'Control', 'Alt', 'Meta', 'CapsLock'];

  // What a key does to the text of a field; nothing for a key that doesn't change it.
  function editOf(e) {
    var command = e.metaKey || e.ctrlKey;
    if (command && !e.altKey && e.key.toLowerCase() === 'a') {
      return function (field) { field.select(); };
    }
    if (command) return null;
    // With Alt these delete a word on a Mac: not an edit to guess at.
    if (e.altKey && (e.key === 'Backspace' || e.key === 'Delete')) return null;
    if (e.key === 'Backspace') return function () { document.execCommand('delete'); };
    if (e.key === 'Delete') return function () { document.execCommand('forwardDelete'); };
    if (e.key.length === 1) return function () { document.execCommand('insertText', false, e.key); };
    return null;
  }

  // Nobody types in a field that has lost the focus: whatever the app writes there is its own. The
  // field a press has just left can still be given keys, each with a visit of the focus, so a late
  // redraw can still bring it an older text.
  document.addEventListener('focusout', function (e) {
    if (!left || left.field !== e.target) typed.delete(e.target);
  }, true);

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
