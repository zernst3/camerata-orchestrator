import { randomUUID } from "node:crypto";
import { mkdir, readFile, rename, rm, writeFile } from "node:fs/promises";
import path from "node:path";
import { Router } from "express";
import multer from "multer";
import { z } from "zod";
import { record } from "@club/audit";
import { config } from "../config.js";
import { many, one, pool, run } from "../db.js";
import { Refusal, found } from "../lib/refusal.js";
import { memberOf, requireRole } from "../middleware/session.js";

/**
 * The papers of the club: minutes, plans and forms that members download, and the letters that the
 * office fills in from a template.
 */
const PAPERS = path.join(config.FILES_DIR, "papers");
const LETTERS = path.join(config.FILES_DIR, "letters");
const INCOMING = path.join(config.FILES_DIR, "incoming");

await mkdir(PAPERS, { recursive: true });

const Id = z.string().uuid();
const Title = z.string().trim().min(1).max(160);

const LARGEST_PAPER = 50 * 1024 * 1024;
const upload = multer({ dest: INCOMING, limits: { fileSize: LARGEST_PAPER, files: 1 } });

export const documentRoutes = Router();

// ── Reading ─────────────────────────────────────────────────────────────────

documentRoutes.get("/", async (req, res) => {
  const words = z.string().trim().max(80).catch("").parse(req.query.q);
  const papers = await many(
    `select d.id, d.title, d.file_name, d.created_at, m.name as added_by
       from documents d join members m on m.id = d.added_by
      where $1 = '' or d.title ilike '%' || $1 || '%'
      order by d.created_at desc
      limit 100`,
    [words.replace(/[%_\\]/g, "\\$&")],
  );
  res.json({ papers });
});

documentRoutes.get("/:id/file", async (req, res) => {
  const paper = found(
    await one("select file_name, stored_as from documents where id = $1", [Id.parse(req.params.id)]),
    "This paper does not exist.",
  );
  res.download(paper.stored_as, paper.file_name, { root: PAPERS });
});

// ── Adding and changing ─────────────────────────────────────────────────────

/** Adds a paper. The form sends the file, its title and the name it gets on the shelf. */
documentRoutes.post("/", requireRole("coach", "office"), upload.single("paper"), async (req, res) => {
  if (!req.file) throw new Refusal(400, "Please choose a file.");
  const form = z.object({ title: Title, shelf: z.string().trim().max(120).optional() }).parse(req.body);
  const storedAs = randomUUID();
  await rename(req.file.path, path.join(PAPERS, storedAs));
  const paper = await one(
    `insert into documents (title, file_name, stored_as, added_by)
     values ($1, $2, $3, $4) returning id`,
    [form.title, form.shelf || req.file.originalname, storedAs, memberOf(res).id],
  );
  await record(pool, "paper added", paper.id);
  res.status(201).json({ id: paper.id });
});

documentRoutes.patch("/:id", requireRole("office"), async (req, res) => {
  const { title } = z.object({ title: Title }).parse(req.body);
  const changed = await run("update documents set title = $2 where id = $1", [Id.parse(req.params.id), title]);
  if (changed === 0) throw new Refusal(404, "This paper does not exist.");
  res.status(204).end();
});

documentRoutes.delete("/:id", requireRole("office"), async (req, res) => {
  const paper = found(
    await one("delete from documents where id = $1 returning id, stored_as", [Id.parse(req.params.id)]),
    "This paper does not exist.",
  );
  await rm(path.join(PAPERS, path.basename(paper.stored_as)), { force: true });
  await record(pool, "paper taken away", paper.id);
  res.status(204).end();
});

// ── From the club's old file box ────────────────────────────────────────────

const LARGEST_COPY = 20_000_000;

/** The body of an answer, or a refusal when it is larger than the club wants to keep. */
async function wholeBody(answer: Response): Promise<Buffer> {
  const parts: Uint8Array[] = [];
  let size = 0;
  for await (const part of answer.body ?? []) {
    size += part.length;
    if (size > LARGEST_COPY) throw new Refusal(413, "This file is too large.");
    parts.push(part);
  }
  return Buffer.concat(parts);
}

/** Which boxes the club has at the file service, for the list in the form. */
documentRoutes.get("/box/list", requireRole("office"), async (_req, res) => {
  const answer = await fetch("https://filebox.example/v2/boxes", {
    headers: { Authorization: `Bearer ${config.FILEBOX_KEY}` },
    signal: AbortSignal.timeout(8_000),
  });
  if (!answer.ok) throw new Refusal(502, "The file box does not answer.");
  const { boxes } = z
    .object({ boxes: z.array(z.object({ name: z.string(), files: z.number() })).max(200) })
    .parse(await answer.json());
  res.json({ boxes });
});

/** Copies one file of the box to the club's own disk and lists it with the papers. */
documentRoutes.post("/box/copy", requireRole("coach", "office"), async (req, res) => {
  const wish = z
    .object({ title: Title, box: z.string().regex(/^[a-z0-9-]{1,60}$/), file: z.string().min(1).max(200) })
    .parse(req.body);
  const answer = await fetch(`https://${wish.box}.filebox.example/raw/${encodeURIComponent(wish.file)}`, {
    signal: AbortSignal.timeout(15_000),
    redirect: "error",
  });
  if (!answer.ok) throw new Refusal(404, "This file is not in the box.");
  const stored = `box-${Date.now()}-${memberOf(res).id}`;
  await writeFile(path.join(PAPERS, stored), await wholeBody(answer));
  const paper = await one(
    `insert into documents (title, file_name, stored_as, added_by)
     values ($1, $2, $3, $4) returning id`,
    [wish.title, path.basename(wish.file), stored, memberOf(res).id],
  );
  res.status(201).json({ id: paper.id });
});

// ── Letters ─────────────────────────────────────────────────────────────────

/** The words between double braces in a template are filled in; everything else stays as it is. */
function fillIn(template: string, words: Record<string, string>): string {
  const safe = (text: string) =>
    text.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c] ?? c);
  return template.replace(/\{\{(\w+)\}\}/g, (_, name: string) => safe(words[name] ?? ""));
}

/** The welcome letter of a new member, ready to print. */
documentRoutes.get("/letters/welcome/:memberId", requireRole("office"), async (req, res) => {
  const member = found(
    await one("select name, created_at from members where id = $1", [Id.parse(req.params.memberId)]),
    "This member does not exist.",
  );
  const template = await readFile(path.join(LETTERS, "welcome.html"), "utf8");
  res.type("html").send(
    fillIn(template, { name: member.name, since: new Date(member.created_at).toISOString().slice(0, 10) }),
  );
});

/** A list of who was in a course, in one of the layouts that the club has. */
documentRoutes.get("/letters/course/:courseId", requireRole("coach", "office"), async (req, res) => {
  const course = found(
    await one("select id, title, starts_at from courses where id = $1", [Id.parse(req.params.courseId)]),
    "This course does not exist.",
  );
  const people = await many(
    `select distinct m.name from attendance a join members m on m.id = a.member_id
      where a.course_id = $1 order by m.name limit 200`,
    [course.id],
  );
  const layout = z.enum(["plain", "with-signatures", "certificate"]).default("plain").parse(req.query.layout);
  const template = await readFile(path.join(LETTERS, `${layout}.html`), "utf8");
  res.type("html").send(
    fillIn(template, {
      title: course.title,
      day: new Date(course.starts_at).toISOString().slice(0, 10),
      people: people.map((person) => person.name).join(", "),
    }),
  );
});

/** The number of papers for the front page of the office. */
documentRoutes.get("/count", requireRole("office"), async (_req, res) => {
  const { papers } = await one("select count(*)::int as papers from documents");
  res.json({ papers });
});
