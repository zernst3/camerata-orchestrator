import { Router } from 'express';
import { z } from 'zod';
import { db, editorsOnly, openai } from './base.js';

const Article = z.object({
  title: z.string().trim().min(3).max(160),
  text: z.string().trim().min(40).max(40_000),
  version: z.number().int().min(0),
});
const Id = z.coerce.number().int().positive();

/** Paragraphs, joined until a passage has about 900 letters. */
function passagesOf(text: string): string[] {
  const passages: string[] = [];
  for (const paragraph of text.split(/\n{2,}/).flatMap((p) => p.match(/[\s\S]{1,1800}/g) ?? [])) {
    const last = passages.at(-1);
    if (last !== undefined && last.length + paragraph.length < 900) {
      passages[passages.length - 1] = `${last}\n\n${paragraph}`;
    } else {
      passages.push(paragraph);
    }
  }
  return passages;
}

export const handbook = Router();

handbook.get('/articles/:id', async (req, res) => {
  const { rows } = await db.query(
    'SELECT id, title, text, version, changed_at FROM articles WHERE id = $1',
    [Id.parse(req.params.id)],
  );
  if (!rows[0]) return void res.status(404).json({ message: 'There is no such article.' });
  res.json(rows[0]);
});

/** An editor saves an article, and its passages are stored again for the search. */
handbook.put('/articles/:id', editorsOnly, async (req, res) => {
  const id = Id.parse(req.params.id);
  const { title, text, version } = Article.parse(req.body);
  const passages = passagesOf(text);
  const { data } = await openai.embeddings.create({
    model: 'text-embedding-3-large',
    dimensions: 1536,
    input: passages.map((passage) => `${title}\n${passage}`),
  });
  const client = await db.connect();
  try {
    await client.query('BEGIN');
    const saved = await client.query(
      `UPDATE articles SET title = $3, text = $4, version = version + 1, changed_at = now()
        WHERE id = $1 AND version = $2`,
      [id, version, title, text],
    );
    if (saved.rowCount === 1) {
      await client.query('DELETE FROM passages WHERE article_id = $1', [id]);
      await client.query(
        `INSERT INTO passages (article_id, place, text, embedding)
         SELECT $1, p.place, p.text, p.embedding::vector
           FROM unnest($2::int[], $3::text[], $4::text[]) AS p (place, text, embedding)`,
        [id, passages.map((_, n) => n), passages, data.map((d) => JSON.stringify(d.embedding))],
      );
    }
    await client.query('COMMIT');
    if (saved.rowCount === 1) return void res.json({ version: version + 1 });
    res.status(409).json({ message: 'Somebody else saved this article. Load it again.' });
  } catch (error) {
    await client.query('ROLLBACK');
    throw error;
  } finally {
    client.release();
  }
});
