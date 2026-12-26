#!/usr/bin/env node
// Do two stylesheets compute to the same styles in a real browser? The second half of the proof
// for scripts/theme-convert.py: that one compares the text with every variable written out, this
// one asks the browser. Needs Node with the `playwright` package and its Chromium.
//
//   node scripts/theme-compare.cjs OLD NEW [FOLDER OF GALLERY PAGES]
//
// OLD and NEW are a style.rs or plain CSS. Without a folder: every rule of both files is laid on
// one element and all its computed values are compared, so rules for hover, focus and states no
// page shows are covered too. Then the whole sheet at once, on one page with an element for every
// selector: only there does one rule override another, a variable reach what is inside, and a value
// the browser ignores leave the one before it. Once wide, once narrow with reduced motion. With the folder that `camerata-ui --gallery` writes: every element
// of every page is compared as well, with both stylesheets.

const fs = require("fs");
const path = require("path");
const { chromium } = require("playwright");

const [oldFile, newFile, pages] = process.argv.slice(2);
if (!oldFile || !newFile) {
  console.error("usage: theme-compare.cjs OLD NEW [FOLDER OF GALLERY PAGES]");
  process.exit(2);
}
const css = (file) => {
  const text = fs.readFileSync(file, "utf8");
  const at = text.indexOf('r#"');
  return at < 0 ? text : text.slice(at + 3, text.indexOf('"#', at + 3));
};

// Runs in the page: the computed values of each rule, laid on one element.
const everyRule = (sheetText) => {
  const style = document.createElement("style");
  style.textContent = sheetText;
  document.head.append(style);
  const el = document.createElement("i");
  el.id = "theme-compare";
  document.body.append(el);
  const computed = getComputedStyle(el);
  const out = [];
  const walk = (rules, inside) => {
    for (const rule of rules) {
      if (rule instanceof CSSStyleRule) {
        // The variables have to stay where the app has them.
        if (rule.selectorText === ":root") continue;
        const selector = rule.selectorText;
        rule.selectorText = "#theme-compare";
        const values = [];
        for (const p of computed) if (!p.startsWith("--")) values.push(`${p}: ${computed.getPropertyValue(p)}`);
        rule.selectorText = selector;
        out.push([`${inside}${selector}`, values]);
      } else if (rule.cssRules && !(rule instanceof CSSKeyframesRule)) {
        walk(rule.cssRules, `${rule.conditionText || rule.name || ""} `);
      }
    }
  };
  walk(style.sheet.cssRules, "");
  style.remove();
  el.remove();
  return out;
};

// Runs in the page: builds an element for every selector of the first sheet, with the elements
// around it that the selector asks for, and compares all of them under both whole sheets.
const wholeSheet = ([before, after]) => {
  // A state one cannot switch on from a script becomes a class. It weighs the same.
  const states = /:(hover|active|focus-visible|focus-within|focus|disabled|enabled|checked|indeterminate|invalid|placeholder-shown|target|visited|link)(?![\w-])/g;
  const asClasses = (selector) => selector.replace(states, ".state-$1");
  const style = document.createElement("style");
  document.head.append(style);
  const each = (rules, visit) => {
    for (const rule of rules) {
      if (rule instanceof CSSStyleRule) visit(rule);
      else if (rule.cssRules && !(rule instanceof CSSKeyframesRule)) each(rule.cssRules, visit);
    }
  };
  const load = (text) => {
    style.textContent = text;
    each(style.sheet.cssRules, (rule) => {
      const selector = asClasses(rule.selectorText);
      if (selector !== rule.selectorText) rule.selectorText = selector;
    });
  };
  // Cuts at top level only, not inside brackets or quotes.
  const cut = (text, at) => {
    const parts = [""];
    let depth = 0, quote = "";
    for (const c of text) {
      if (quote) quote = c === quote ? "" : quote;
      else if (c === '"' || c === "'") quote = c;
      else if (c === "(" || c === "[") depth += 1;
      else if (c === ")" || c === "]") depth -= 1;
      if (!depth && !quote && at.includes(c)) parts.push(c, "");
      else parts[parts.length - 1] += c;
    }
    return parts;
  };
  const make = (compound) => {
    // `:is(.a, .b)` is built as its first choice, `:not(…)` as nothing.
    const plain = compound.replace(/:(is|where)\(([^,()]*)[^()]*\)/g, "$2").replace(/:not\((?:[^()]|\([^()]*\))*\)/g, "");
    const tag = /^[a-zA-Z][\w-]*/.exec(plain);
    const el = document.createElement(tag ? tag[0] : "div");
    for (const [, name, , value] of plain.matchAll(/\[([\w-]+)(?:([~|^$*]?=)["']?([^"'\]]*)["']?)?\]/g)) el.setAttribute(name, value || "");
    const rest = plain.replace(/\[[^\]]*\]/g, "");
    for (const [, name] of rest.matchAll(/\.([\w-]+)/g)) el.classList.add(name);
    const id = /#([\w-]+)/.exec(rest);
    if (id) el.id = id[1];
    return el;
  };
  load(before);
  const selectors = new Set();
  each(style.sheet.cssRules, (rule) => cut(rule.selectorText, ",").forEach((s, i) => i % 2 || selectors.add(s.trim())));
  const shown = [], notBuilt = [];
  for (const selector of selectors) {
    const bare = selector.replace(/::[\w-]+(\([^)]*\))?/g, "").trim() || "div";
    if (/^(:root|html|body|\*)$/.test(bare)) continue;
    const parts = cut(bare.replace(/\s*([>+~])\s*(?![^[]*\])/g, "$1").replace(/\s+/g, " "), " >+~");
    const around = document.createElement("div");
    document.body.append(around);
    let el = null;
    parts.forEach((part, i) => {
      if (i % 2) return;
      if (/^(:root|html|body)$/.test(part)) return;
      const next = make(part);
      if (!el) around.append(next);
      else if (" >".includes(parts[i - 1])) el.append(next);
      else el.after(next);
      el = next;
    });
    let fits = false;
    try { fits = !!el && el.matches(bare); } catch { /* counted below */ }
    if (fits) shown.push([selector, el]);
    else {
      around.remove();
      notBuilt.push(selector);
    }
  }
  shown.push(["html", document.documentElement], ["body", document.body]);
  const read = () => shown.map(([, el]) => ["", "::before", "::after"].map((part) => {
    const c = getComputedStyle(el, part || null);
    if (part && c.content === "none") return "";
    let s = "";
    for (const p of c) if (!p.startsWith("--")) s += `${p}: ${c.getPropertyValue(p)}\n`;
    return s;
  }));
  // Something moving would differ by the moment it is looked at.
  const still = document.createElement("style");
  still.textContent = "*, ::before, ::after { transition-property: none !important; animation-play-state: paused !important; animation-delay: 0s !important; }";
  document.head.append(still);
  const a = read();
  load(after);
  const b = read();
  const wrong = [];
  a.forEach((parts, i) => parts.forEach((was, k) => {
    if (was === b[i][k]) return;
    const now = b[i][k].split("\n");
    was.split("\n").forEach((line, n) => line !== now[n] && wrong.push(`${shown[i][0]}: ${line} became ${now[n]}`));
  }));
  return { elements: shown.length, notBuilt, wrong };
};

// Runs in the page: puts the other stylesheet in place of the app's and compares every element.
const everyElement = ([before, after]) => {
  const sheet = [...document.querySelectorAll("style")].find((s) => s.textContent.includes("--accent-wash"));
  if (!sheet) return null;
  const still = document.createElement("style");
  // Something moving would differ by the moment it is looked at.
  still.textContent = "*, ::before, ::after { transition-property: none !important; animation-play-state: paused !important; animation-delay: 0s !important; }";
  document.head.append(still);
  const all = [...document.body.querySelectorAll("*")];
  const read = (text) => {
    sheet.textContent = text;
    return all.map((el) => ["", "::before", "::after"].map((part) => {
      const c = getComputedStyle(el, part || null);
      if (part && c.content === "none") return "";
      let s = "";
      for (const p of c) if (!p.startsWith("--")) s += `${p}: ${c.getPropertyValue(p)}\n`;
      return s;
    }));
  };
  const a = read(before);
  const b = read(after);
  const wrong = [];
  a.forEach((parts, i) => parts.forEach((was, k) => {
    if (was === b[i][k]) return;
    const now = b[i][k].split("\n");
    was.split("\n").forEach((line, n) => line !== now[n] && wrong.push(`${all[i].className || all[i].tagName}: ${line} became ${now[n]}`));
  }));
  return { elements: all.length, wrong };
};

const find = (dir) => fs.readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
  const at = path.join(dir, e.name);
  return e.isDirectory() ? find(at) : at.endsWith(".html") ? [at] : [];
});

(async () => {
  const [before, after] = [css(oldFile), css(newFile)];
  const browser = await chromium.launch();
  const open = async () => {
    const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
    // Nothing is fetched: only the files themselves.
    await page.route("**/*", (r) => (/^(file|data|about):/.test(r.request().url()) ? r.continue() : r.abort()));
    return page;
  };
  const wrong = [];
  const page = await open();
  await page.setContent("<!doctype html><html><head></head><body></body></html>");
  const [a, b] = [await page.evaluate(everyRule, before), await page.evaluate(everyRule, after)];
  if (a.length !== b.length) wrong.push(`${a.length} rules before, ${b.length} after`);
  else a.forEach(([selector, values], i) => values.forEach((v, n) => v !== b[i][1][n] && wrong.push(`${selector}: ${v} became ${b[i][1][n]}`)));
  console.log(`${a.length} rules compared`);

  for (const [name, width, reducedMotion] of [["wide", 1440, "no-preference"], ["narrow, reduced motion", 700, "reduce"]]) {
    await page.setViewportSize({ width, height: 900 });
    await page.emulateMedia({ reducedMotion });
    await page.setContent("<!doctype html><html><head></head><body></body></html>");
    const found = await page.evaluate(wholeSheet, [before, after]);
    console.log(`${found.elements} elements on one page compared under the whole sheet (${name})`);
    if (found.notBuilt.length) console.log(`  no element made for ${found.notBuilt.length} selectors: ${found.notBuilt.slice(0, 8).join(" | ")}`);
    wrong.push(...found.wrong.map((w) => `whole sheet, ${name}: ${w}`));
  }

  if (pages) {
    const files = find(pages);
    let elements = 0, seen = 0;
    const next = async () => {
      const tab = await open();
      for (let file; (file = files.pop()); ) {
        await tab.goto(`file://${path.resolve(file)}`, { waitUntil: "domcontentloaded" });
        const found = await tab.evaluate(everyElement, [before, after]);
        if (!found) continue;
        seen += 1;
        elements += found.elements;
        wrong.push(...found.wrong.map((w) => `${path.basename(path.dirname(file))}/${path.basename(file)}: ${w}`));
      }
    };
    await Promise.all([next(), next(), next()]);
    console.log(`${elements} elements on ${seen} pages compared`);
    if (!seen) wrong.push("no page holds the stylesheet of the app");
  }
  await browser.close();
  console.log(wrong.length ? `${wrong.length} differences:\n${wrong.slice(0, 40).join("\n")}` : "Everything computes to the same styles.");
  process.exit(wrong.length ? 1 : 0);
})();
