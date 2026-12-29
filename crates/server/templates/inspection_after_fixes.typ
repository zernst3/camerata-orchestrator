// The report of the inspection after the fixes: one or two pages, and an annex when the list is
// long. Every sentence comes from `reinspection::after_fixes::page`; this file only lays it out.
// Colours, fonts and sizes are the brand tokens of `audit_report.typ`
// (docs/design/2026-10-27_pdf-brand-guide.md).
#let d = json("data.json")

#let ink = rgb("#0F1826")
#let ink_soft = rgb("#47536A")
#let ink_faint = rgb("#6B7690")
#let accent = rgb("#2B5580")
#let accent_deep = rgb("#1B3A56")
#let vivid = rgb("#0C22F2")
#let vivid_mist = rgb("#E5E8FE")
#let bg_blue = rgb("#E9F0FA")
#let line_c = color.mix((ink, 8%), (white, 92%))
#let line_strong = color.mix((ink, 14%), (white, 86%))
#let chip_fill = color.mix((ink, 4.5%), (white, 95.5%))
#let sans = "Inter"
#let mono = "JetBrains Mono"

#let title = "Inspection After the Fixes"
#set document(title: title)

// A long path has no break character of its own. Zero-width spacing lets it wrap and leaves the
// text that is copied out as it is.
#let breakable(s, n: 30) = {
  let clusters = s.clusters()
  let out = ()
  let i = 0
  while i < clusters.len() {
    let e = calc.min(i + n, clusters.len())
    out.push(clusters.slice(i, e).join())
    i = e
  }
  if out.len() == 0 { [] } else { out.intersperse(h(0pt, weak: true)).join() }
}

#set page(
  paper: "us-letter",
  margin: (x: 2cm, top: 1.9cm, bottom: 1.8cm),
  header: if d.example {
    align(center, box(fill: vivid_mist, stroke: 0.75pt + vivid, inset: (x: 8pt, y: 3pt), radius: 99pt,
      text(font: sans, size: 8pt, weight: 600, fill: vivid)[EXAMPLE: made from made-up data]))
  },
  footer: context [
    #set text(font: mono, size: 7.5pt, fill: ink_faint)
    #line(length: 100%, stroke: 0.5pt + line_c)
    #v(-4pt)
    #align(center)[#if d.confidential != "" [#d.confidential, ]inspection report (advisory, not an assurance), page #counter(page).display()]
  ],
)
#set text(font: sans, size: 9pt, fill: ink_soft, lang: "en")
#set par(leading: 0.62em, spacing: 0.8em)
#show heading.where(level: 1): it => block(above: 13pt, below: 6pt, sticky: true,
  text(size: 11.5pt, weight: 600, fill: ink, it.body))

#let th(body) = text(size: 8pt, weight: 600, fill: accent_deep, body)
#let rules = (x, y) => if y == 0 { (bottom: 0.75pt + line_strong) } else { (bottom: 0.5pt + line_c) }
#let severity(sev) = {
  let bg = if sev == "critical" { vivid_mist } else { chip_fill }
  let fg = if sev == "critical" { vivid } else { accent }
  box(fill: bg, inset: (x: 5pt, y: 2pt), radius: 99pt, text(fill: fg, size: 7pt, weight: 600, upper(sev)))
}
#let small(body) = text(size: 8pt, fill: ink_faint, body)

#let count_table(items) = table(
  columns: items.map(_ => 1fr),
  stroke: rules,
  inset: (x: 4pt, y: 4pt),
  align: center,
  ..items.map(c => th(c.label)),
  ..items.map(c => text(size: 12pt, weight: 600, fill: ink, str(c.count))),
)

#let problem_row(p) = (
  severity(p.severity),
  [#text(fill: ink, breakable(p.headline, n: 60)) \ #small(breakable(p.place))],
  [#text(weight: 600, fill: if p.status == "Fixed" { ink } else { vivid }, p.status)#if p.detail != "" [ \ #small(breakable(p.detail))]#if p.decision != "" [ \ #small[Decided before: #p.decision]]],
)
#let problem_table(rows) = table(
  columns: (auto, 1fr, 5.6cm),
  stroke: rules,
  inset: (x: 4pt, y: 3.5pt),
  table.header(th("Severity"), th("Problem in the original report"), th("Now")),
  ..rows.map(problem_row).flatten(),
)
#let new_table(rows) = table(
  columns: (auto, 1fr, 5.6cm),
  stroke: rules,
  inset: (x: 4pt, y: 3.5pt),
  table.header(th("Severity"), th("New problem"), th("Where")),
  ..rows.map(p => (
    severity(p.severity),
    text(fill: ink, breakable(p.headline, n: 60)),
    [#breakable(p.place) \ #small(p.detail)],
  )).flatten(),
)

// ── The pages ────────────────────────────────────────────────────────────
#if d.cover.brand != none [
  #if d.brand_mark { box(baseline: 30%, image("brand-mark-small.svg", height: 14pt)) + h(5pt) }
  #text(size: 8.5pt, weight: 600, tracking: 0.14em, fill: ink)[#upper(d.cover.brand)]
  #v(2pt)
]
#text(size: 20pt, weight: 600, tracking: -0.024em, fill: ink, title)
#if d.cover.client_name != "" [ \ #text(size: 11pt, fill: ink_soft, d.cover.client_name)]

#table(
  columns: (1fr, auto, auto),
  stroke: rules,
  inset: (x: 4pt, y: 4pt),
  th("Repository"), th([Original inspection, #d.original_date]), th([Final commit, inspected #d.final_date]),
  ..d.repos.map(r => (r.name, text(font: mono, size: 8pt, r.original_commit), text(font: mono, size: 8pt, r.final_commit))).flatten(),
)

#block(fill: bg_blue, inset: 11pt, radius: 8pt, width: 100%, above: 10pt, below: 10pt,
  text(size: 11pt, weight: 600, fill: ink, d.claim.join(" ")))

= Problems in the original report
#count_table(d.original_counts)

= The critical and high ones now
#count_table(d.major_counts)

#let main_old = d.problems.slice(0, calc.min(d.problems.len(), d.main_rows))
#let rest_old = d.problems.slice(main_old.len())
#let room = d.main_rows - main_old.len()
#let main_new = d.new_problems.slice(0, calc.min(d.new_problems.len(), room))
#let rest_new = d.new_problems.slice(main_new.len())
#let annex = rest_old.len() + rest_new.len() > 0

#if main_old.len() > 0 { problem_table(main_old) }
#if main_new.len() > 0 [
  = New critical and high problems
  #new_table(main_new)
]
#if annex [
  #small[#(rest_old.len() + rest_new.len()) more on the annex page after this report.]
]

= What remains
#for s in d.remaining [- #s
]

= How it was checked
#for s in d.checked [- #s
]

#v(4pt)
#line(length: 100%, stroke: 0.5pt + line_strong)
#text(weight: 600, fill: ink, d.prepared)

#small[Original report: package SHA-256 #text(font: mono, size: 7pt, breakable(d.original_package, n: 16)) \ Data of this report: SHA-256 #text(font: mono, size: 7pt, breakable(d.data_hash, n: 16))]

#if annex [
  #pagebreak()
  = #d.annex_title
  #if rest_old.len() > 0 { problem_table(rest_old) }
  #if rest_new.len() > 0 { new_table(rest_new) }
]
