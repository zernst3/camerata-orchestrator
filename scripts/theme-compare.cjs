#!/usr/bin/env node
// Do two stylesheets compute to the same styles in a real browser? The second half of the proof
// for scripts/theme-convert.py: that one compares the text with every variable written out, this
// one asks the browser. Needs Node with the `playwright` package and its Chromium.
//
//   node scripts/theme-compare.cjs OLD NEW [FOLDER OF GALLERY PAGES]
//
// OLD and NEW are a style.rs or plain CSS. Without a folder: every rule of both files is laid on
// one element and all its computed values are compared, so rules for hover, focus and states no
// page shows are covered too. With the folder that `camerata-ui --gallery` writes: every element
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
