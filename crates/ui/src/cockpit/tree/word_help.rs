//! The words of the triage table explain themselves: on hover with the browser's own `title`, and
//! on keyboard focus with a bubble that shows the same text.
//!
//! The texts come from `camerata_ui_core::tree::word_help`. This file only puts them on the page:
//! the table crate draws a head as plain text with no hook for a `title`, so the three heads get
//! theirs from [`word_help_js`] when the table mounts and whenever it draws its heads again.

use camerata_ui_core::tree::word_help::head_hovers;

/// The script of one mounted review table. It gives the heads their hover text and a tab stop,
/// shows the bubble for a head or a cell that has the keyboard focus, and gives the focus back to
/// the tree on the next key. Esc hides the bubble and Tab goes on.
///
/// A scroll can take the row with the focus out of the table, or draw another row in its place.
/// The browser then leaves the focus on `body` and says nothing, and the tree would get no key
/// any more. So the script remembers the word that has the focus (`held`) and gives the focus to
/// the tree as soon as that word is gone. A person who clicks away leaves the word on the page,
/// so nothing is taken back from them.
pub(super) fn word_help_js(region_id: &str) -> String {
    let heads = serde_json::to_string(&head_hovers()).unwrap_or_else(|_| "[]".to_string());
    WORD_HELP_JS
        .replace("HEADS_JSON", &heads)
        .replace("REGION_ID", region_id)
}

const WORD_HELP_JS: &str = r#"
(function () {
  if (window.__camerataWordHelpOff) window.__camerataWordHelpOff();
  const heads = new Map(HEADS_JSON);
  const spot = '.review-table [data-word-help][tabindex]';
  let bubble = null, of = null, check = null, held = null, row = null, cells = [];
  const hide = () => {
    clearInterval(check);
    if (bubble) bubble.remove();
    bubble = of = null;
  };
  const place = () => {
    if (!bubble) return;
    const at = of.getBoundingClientRect(), box = bubble.getBoundingClientRect();
    const below = at.bottom + 4;
    bubble.style.left = Math.max(8, Math.min(at.left, innerWidth - box.width - 8)) + 'px';
    bubble.style.top = (below + box.height > innerHeight ? Math.max(8, at.top - box.height - 4) : below) + 'px';
  };
  const show = (el) => {
    hide();
    const text = el.getAttribute('title');
    if (!text) return;
    of = el;
    bubble = document.createElement('div');
    bubble.className = 'word-help-bubble';
    bubble.setAttribute('role', 'tooltip');
    bubble.textContent = text;
    document.body.appendChild(bubble);
    place();
    // A row that is drawn again or taken away sends no focusout.
    check = setInterval(() => { if (document.activeElement !== el) hide(); }, 250);
  };
  const toTree = () => {
    const region = document.getElementById('REGION_ID');
    if (region) region.focus({ preventScroll: true });
  };
  const isSpot = (el) => el.isConnected && el.matches(spot);
  const lost = () => {
    if (!held || isSpot(held)) return;
    const now = document.activeElement;
    const nowhere = !now || now === document.body || now === held;
    held = null;
    if (nowhere) { hide(); toTree(); }
  };
  const sameHeads = () => row && row.isConnected && row.children.length === cells.length &&
    cells.every(([th, text], i) => th === row.children[i] && th.textContent === text);
  const label = () => {
    if (sameHeads()) return;
    const ths = [...document.querySelectorAll('.review-table thead th')];
    row = ths.length ? ths[0].parentElement : null;
    cells = ths.map((th) => [th, th.textContent]);
    for (const th of ths) {
      const text = heads.get(th.textContent.trim());
      if (text && th.title !== text) {
        th.title = text;
        th.tabIndex = 0;
        th.setAttribute('data-word-help', '');
      } else if (!text && th.hasAttribute('data-word-help')) {
        for (const a of ['title', 'tabindex', 'data-word-help']) th.removeAttribute(a);
      }
    }
  };
  const spotOf = (e) => e.target && e.target.closest ? e.target.closest(spot) : null;
  const focused = (e) => {
    const el = spotOf(e);
    held = el && el === e.target ? el : null;
    if (held && el.matches(':focus-visible')) show(el); else hide();
  };
  const left = () => {
    hide();
    // The word is still on the page, so the person took the focus away: nothing is lost.
    setTimeout(() => { if (held && isSpot(held) && document.activeElement !== held) held = null; }, 0);
  };
  const key = (e) => {
    if (e.key === 'Escape') hide();
    if (['Escape', 'Tab', 'Shift', 'Control', 'Alt', 'Meta'].includes(e.key) || e.ctrlKey || e.metaKey) return;
    if (!spotOf(e)) return;
    hide();
    setTimeout(() => {
      const now = document.activeElement;
      if (!now || now === document.body || now.matches(spot)) toTree();
    }, 0);
  };
  const watch = new MutationObserver(() => { label(); lost(); });
  let tries = 0, start = null;
  const attach = () => {
    const table = document.querySelector('.review-table');
    if (table) { watch.observe(table, { childList: true, subtree: true, attributes: true, attributeFilter: ['tabindex'] }); label(); }
    else if (tries++ < 100) start = setTimeout(attach, 20);
  };
  attach();
  document.addEventListener('focusin', focused, true);
  document.addEventListener('focusout', left, true);
  document.addEventListener('keydown', key, true);
  document.addEventListener('scroll', place, true);
  window.__camerataWordHelpOff = () => {
    hide();
    clearTimeout(start);
    watch.disconnect();
    document.removeEventListener('focusin', focused, true);
    document.removeEventListener('focusout', left, true);
    document.removeEventListener('keydown', key, true);
    document.removeEventListener('scroll', place, true);
    window.__camerataWordHelpOff = null;
  };
})();
"#;

/// Starts the script for a table that just mounted. It stops the one of the table before it.
pub(super) fn start_word_help() {
    dioxus::document::eval(&word_help_js(super::TREE_REGION_ID));
}

#[cfg(test)]
mod tests;
