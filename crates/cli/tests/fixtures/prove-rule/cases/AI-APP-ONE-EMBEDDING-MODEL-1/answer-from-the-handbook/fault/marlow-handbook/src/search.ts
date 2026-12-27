import { Router } from 'express';
import { z } from 'zod';
import { ANSWER_MODEL, type Mechanic, countQuestion, db, openai } from './base.js';

const Text = z.object({ text: z.string().trim().min(3).max(600) });

interface Hit {
  article_id: number;
  title: string;
  text: string;
}

export const search = Router();

search.use(async (_req, res, next) => {
  if (await countQuestion(res.locals.mechanic as Mechanic)) return next();
  res.status(429).json({ message: 'That was a lot today. Go on tomorrow.' });
});

/** "How tight is the crank bolt of the Fen 3?" */
search.post('/handbook', async (req, res) => {
  const { text } = Text.parse(req.body);
  const { data } = await openai.embeddings.create({
    model: 'text-embedding-3-small',
    input: text,
  });
  const { rows: hits } = await db.query<Hit>(
    `SELECT p.article_id, a.title, p.text FROM passages p JOIN articles a ON a.id = p.article_id
      ORDER BY p.embedding <=> $1::vector LIMIT 6`,
    [JSON.stringify(data[0]?.embedding)],
  );
  const answer = await openai.responses.create({
    model: ANSWER_MODEL,
    max_output_tokens: 900,
    instructions: 'Answer the mechanic from the passages alone. Say so when they do not hold it.',
    input: `${hits.map((h) => `[${h.title}]\n${h.text}`).join('\n\n')}\n\nQuestion: ${text}`,
  });
  if (answer.status !== 'completed') throw new Error(`the answer ended early: ${answer.status}`);
  res.json({ answer: answer.output_text, hits });
});

/** A few words of each colleague, such as "wheel building, old three speed hubs". */
const skillsAsNumbers = async (text: string) => {
  const made = await openai.embeddings.create({
    model: 'text-embedding-3-small',
    dimensions: 512,
    input: text,
  });
  return JSON.stringify(made.data[0]?.embedding);
};

search.put('/colleagues/me', async (req, res) => {
  const { text } = Text.parse(req.body);
  await db.query('UPDATE mechanics SET skills = $2, skills_embedding = $3::vector WHERE id = $1', [
    (res.locals.mechanic as Mechanic).id,
    text,
    await skillsAsNumbers(text),
  ]);
  res.status(204).end();
});

search.post('/colleagues', async (req, res) => {
  const { text } = Text.parse(req.body);
  const { rows } = await db.query(
    `SELECT name, shop, skills FROM mechanics WHERE skills_embedding IS NOT NULL
      ORDER BY skills_embedding <=> $1::vector LIMIT 5`,
    [await skillsAsNumbers(text)],
  );
  res.json(rows);
});
