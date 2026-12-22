//! Opening a place in the Review tree and waiting until its detail pane holds still (#1193, #1550),
//! with the page probes that say what moved. Part of [`Stack`].

use super::{js_str, Stack};

#[allow(dead_code)]
impl Stack {
    /// Record, frame by frame, every change in where the detail pane and its decision buttons are
    /// (idempotent), so a press the guard stops can say what moved the page under it (#1193).
    pub fn install_layout_probe(&self) {
        self.js(LAYOUT_PROBE_JS);
    }

    /// What [`Self::install_layout_probe`] saw, one line per change.
    pub(super) fn layout_timeline(&self) -> String {
        self.js_string("(window.__layout || ['no layout probe was installed']).join(' | ')")
    }

    /// Start counting the app's follow-the-cursor scrolls in `window.__followed` (idempotent).
    pub fn install_follow_probe(&self) {
        self.js(FOLLOW_PROBE_JS);
    }

    /// Put the cursor on the tree row at `place` (`path:line`) and wait for its detail to show,
    /// for the page to have followed the cursor to the row and for the page to settle (#1193).
    ///
    /// The tree follows its cursor with `scrollIntoView` on the focused row, sent after the render
    /// that draws the pane and run two animation frames later. On a slow machine that scroll lands
    /// after the pane is drawn and moves the sticky pane under a pointer already aimed at its
    /// buttons (the press guard then stops the press: the page moved after the last check). The
    /// page's own follow is the real state change, so it is what is waited on: a probe counts the
    /// `scrollIntoView` calls made on a focused row, and the pane is pressed only once one has run
    /// since the click. The detail also draws its decision buttons first and the rest of the pane
    /// (what the place carries, what it duplicates) after, so the page is then let to settle.
    ///
    /// The tree's key hint under the list used to be taller while the tree held the focus, and the
    /// page draws that change after a round trip to the server: pressing a button on the pane took
    /// the focus off the tree and the pane then moved under the press (#1550). The hint now keeps
    /// one height, which `pane_holds_still` proves: it opens its row with
    /// [`Self::open_site_detail_holding_the_tree_focus`]. Here the focus is still taken off the
    /// tree first, by a press on a part of the pane that does nothing, and the hint is waited on
    /// until it has changed, so no redraw is on its way when a decision is pressed.
    pub fn open_site_detail(&self, place: &str) {
        self.open_site_detail_holding_the_tree_focus(place);
        self.click(".site-detail .site-detail-where", "");
        self.wait_for(
            "the tree's key hint to say the keys are off",
            "T.count('.tree-keys') === 0 || T.has('.tree-keys', 'Keys are off')",
        );
    }

    /// [`Self::open_site_detail`] without the step that takes the focus off the tree: the tree
    /// still holds it when this returns.
    pub fn open_site_detail_holding_the_tree_focus(&self, place: &str) {
        self.install_layout_probe();
        let after = self.press_row(".site-row .col-loc", place);
        self.wait_for(
            "the detail pane",
            &format!(
                "T.has('.site-detail .site-detail-where', {})",
                js_str(place)
            ),
        );
        after.wait(self);
    }

    /// Click the first tree row matching `selector` and `text` and say what to wait for before
    /// the pane is pressed: [`AfterRowPress::wait`] waits for the page's follow-scroll and lets the
    /// page settle. Call it after the test's own wait for the pane to show (#1193).
    pub fn press_row(&self, selector: &str, text: &str) -> AfterRowPress {
        let after = self.begin_row_press();
        self.click(selector, text);
        after
    }

    /// Note where the page stands just before a tree row is pressed by other means (a script that
    /// picks one of several twins), for [`AfterRowPress::wait`] (#1193).
    pub fn begin_row_press(&self) -> AfterRowPress {
        self.install_follow_probe();
        AfterRowPress {
            followed: self.js("window.__followed").as_u64().unwrap_or(0),
            mark: self.mark(),
        }
    }
}

/// What a tree row press waits on once its pane shows (see [`Stack::press_row`]).
#[allow(dead_code)]
pub struct AfterRowPress {
    followed: u64,
    mark: usize,
}

#[allow(dead_code)]
impl AfterRowPress {
    /// Wait for the page's follow-scroll to have run since the press, then let the page settle.
    pub fn wait(&self, stack: &Stack) {
        stack.wait_for(
            "the page to follow the cursor to its row",
            &format!("window.__followed > {}", self.followed),
        );
        stack.settle(self.mark, &[]);
    }
}

/// Records in `window.__layout`, frame by frame, every change in where the detail pane and its
/// decision buttons are and in what sits above them. Installed once per page load.
const LAYOUT_PROBE_JS: &str = r#"
if (!window.__layoutProbe) {
  window.__layoutProbe = true;
  window.__layout = [];
  const t0 = performance.now();
  window.__layoutT0 = t0;
  let last = '';
  const scrolls = (el) => {
    const out = [];
    for (let a = el; a; a = a.parentElement) {
      if (a.scrollHeight > a.clientHeight + 1 && a.scrollTop) out.push((a.id || a.className || a.tagName) + '=' + Math.round(a.scrollTop));
    }
    return out.join(';') || 'none';
  };
  // The height of what sits above the pane, ancestor by ancestor up to the scrolling cockpit: a
  // change in one of these moves the pane with no scroll at all.
  const above = (el) => {
    const out = [];
    for (let a = el; a && !(a.classList && a.classList.contains('cockpit-scroll')); a = a.parentElement) {
      let sum = 0;
      for (let p = a.previousElementSibling; p; p = p.previousElementSibling) sum += p.getBoundingClientRect().height;
      if (sum) out.push((a.id || String(a.className).split(' ')[0] || a.tagName) + ':' + Math.round(sum));
    }
    return out.join(';') || 'none';
  };
  const box = (el) => {
    if (!el) return 'absent';
    const r = el.getBoundingClientRect();
    return [r.left, r.top, r.width, r.height].map(Math.round).join(',');
  };
  // Which element of the tree's list changed height (the list is above the pane, so a change
  // there moves it): one line per element, naming it and its heights before and after.
  const heights = new Map();
  const listChanges = () => {
    const out = [];
    const els = document.querySelectorAll('.tree-left > *, .tree-region > *, .tree-region tr, .tree-region .tree-node');
    for (const el of els) {
      const h = Math.round(el.getBoundingClientRect().height);
      const was = heights.get(el);
      if (was !== undefined && was !== h) {
        const name = el.tagName + '.' + String(el.className).split(' ').slice(0, 3).join('.');
        out.push(name + ' "' + (el.textContent || '').trim().slice(0, 40) + '" ' + was + '->' + h);
      }
      heights.set(el, h);
    }
    return out;
  };
  const frame = () => {
    for (const change of listChanges()) {
      if (window.__layout.length < 200) {
        window.__layout.push(Math.round(performance.now() - t0) + 'ms LIST ' + change);
      }
    }
    const pane = document.querySelector('.site-detail');
    const now = 'pane ' + box(pane) + ' confirmed ' + box(document.getElementById('site-detail-decide-confirmed')) +
      ' merge ' + box(document.querySelector('.site-detail-merge')) +
      ' page-scroll ' + Math.round(window.scrollY) + ' scrolled-ancestors ' + (pane ? scrolls(pane) : '-') +
      ' above-pane ' + (pane ? above(pane) : '-') +
      ' lines ' + (pane ? pane.querySelectorAll('.site-detail-line').length : 0);
    if (now !== last && window.__layout.length < 200) {
      window.__layout.push(Math.round(performance.now() - t0) + 'ms ' + now);
      last = now;
    }
    requestAnimationFrame(frame);
  };
  requestAnimationFrame(frame);
}
"#;

/// Counts the `scrollIntoView` calls the app makes on a focused row (its follow-the-cursor scroll),
/// in `window.__followed`. Installed once per page load.
const FOLLOW_PROBE_JS: &str = r#"
if (!window.__followProbe) {
  window.__followProbe = true;
  window.__followed = 0;
  const original = Element.prototype.scrollIntoView;
  Element.prototype.scrollIntoView = function (...args) {
    if (this.classList && this.classList.contains('focused')) {
      window.__followed += 1;
      if (window.__layout && window.__layoutT0 !== undefined && window.__layout.length < 200) {
        const r = this.getBoundingClientRect();
        window.__layout.push(Math.round(performance.now() - window.__layoutT0) + 'ms FOLLOW on ' + this.tagName +
          '.' + this.className + ' at ' + [r.left, r.top, r.width, r.height].map(Math.round).join(','));
      }
    }
    return original.apply(this, args);
  };
}
"#;
