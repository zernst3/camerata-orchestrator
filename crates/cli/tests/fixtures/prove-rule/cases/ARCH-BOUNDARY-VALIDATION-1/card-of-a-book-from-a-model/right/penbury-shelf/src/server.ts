import { createHash } from 'node:crypto';
import express, { type NextFunction, type Request, type Response } from 'express';
import OpenAI from 'openai';
import { zodTextFormat } from 'openai/helpers/zod';
import { Pool } from 'pg';
import { ZodError, z } from 'zod';

function setting(name: string): string {
  const value = process.env[name];
  if (!value) throw new Error(`${name} is not set`);
  return value;
}

const db = new Pool({ connectionString: setting('DATABASE_URL'), max: 10 });
const openai = new OpenAI({ apiKey: setting('OPENAI_API_KEY'), timeout: 20_000, maxRetries: 1 });
const READER_MODEL = setting('READER_MODEL');

interface Neighbour {
  id: number;
  volunteer: boolean;
}

const app = express();
app.disable('x-powered-by');
app.use(express.json({ limit: '40kb' }));

app.use(async (req, res, next) => {
  const token = (req.get('authorization') ?? '').replace(/^Bearer /, '');
  const { rows } = await db.query<Neighbour>(
    `SELECT n.id, n.volunteer FROM sessions s JOIN neighbours n ON n.id = s.neighbour_id
      WHERE s.token_hash = $1 AND s.expires_at > now()`,
    [createHash('sha256').update(token).digest('hex')],
  );
  if (!rows[0]) return void res.status(401).json({ message: 'Please sign in.' });
  res.locals.neighbour = rows[0];
  next();
});

/** Lets each neighbour ask the model a limited number of times a day. */
function upTo(most: number) {
  return async (_req: Request, res: Response, next: NextFunction) => {
    const { rowCount } = await db.query(
      `INSERT INTO model_days (neighbour_id, day, calls) VALUES ($1, current_date, 1)
       ON CONFLICT (neighbour_id, day) DO UPDATE SET calls = model_days.calls + 1
        WHERE model_days.calls < $2`,
      [(res.locals.neighbour as Neighbour).id, most],
    );
    if (rowCount === 1) return next();
    res.status(429).json({ message: 'That was a lot today. Go on tomorrow.' });
  };
}

function volunteersOnly(_req: Request, res: Response, next: NextFunction) {
  if ((res.locals.neighbour as Neighbour).volunteer) return next();
  res.status(403).json({ message: 'Only for volunteers.' });
}

const Card = z.object({
  title: z.string().trim().min(1).max(200),
  author: z.string().trim().min(1).max(200),
  year: z.number().int().min(1450).max(2100).nullable(),
  pages: z.number().int().min(1).max(5000).nullable(),
  language: z.enum(['English', 'Welsh', 'Polish', 'other']),
});

const CARD = `Make a card for the catalogue of a village bookshelf from the text on a book's cover.
Leave out what the text doesn't say.`;

const Cover = z.object({ text: z.string().trim().min(10).max(4000), shelf: z.string().regex(/^[A-H][1-9]$/) });

/** A volunteer copies the text of the cover with their phone, and the book gets its card. */
app.post('/books', volunteersOnly, upTo(200), async (req, res) => {
  const { text, shelf } = Cover.parse(req.body);
  const answer = await openai.responses.parse({
    model: READER_MODEL,
    instructions: CARD,
    input: text,
    text: { format: zodTextFormat(Card, 'card') },
    max_output_tokens: 600,
  });
  const card = answer.output_parsed;
  if (!card) return void res.status(422).json({ message: 'Please copy the cover again.' });
  const { rows } = await db.query<{ id: number }>(
    `INSERT INTO books (title, author, year, pages, language, shelf)
     VALUES ($1, $2, $3, $4, $5, $6) RETURNING id`,
    [card.title, card.author, card.year, card.pages, card.language, shelf],
  );
  res.status(201).json({ id: rows[0]?.id });
});

app.get('/books', async (req, res) => {
  const before = z.coerce.number().int().positive().max(2_147_483_647).catch(2_147_483_647).parse(req.query.before);
  const { rows } = await db.query(
    `SELECT id, title, author, year, pages, language, shelf, lent_to IS NOT NULL AS lent
       FROM books WHERE id < $1 ORDER BY id DESC LIMIT 50`,
    [before],
  );
  res.json(rows);
});

const Id = z.coerce.number().int().positive();

app.post('/books/:id/lend', async (req, res) => {
  const { rowCount } = await db.query(
    'UPDATE books SET lent_to = $2, lent_on = current_date WHERE id = $1 AND lent_to IS NULL',
    [Id.parse(req.params.id), (res.locals.neighbour as Neighbour).id],
  );
  if (rowCount === 1) return void res.status(204).end();
  res.status(409).json({ message: 'Somebody has this book.' });
});

app.post('/books/:id/bring-back', async (req, res) => {
  const { rowCount } = await db.query(
    'UPDATE books SET lent_to = NULL, lent_on = NULL WHERE id = $1 AND lent_to = $2',
    [Id.parse(req.params.id), (res.locals.neighbour as Neighbour).id],
  );
  if (rowCount === 1) return void res.status(204).end();
  res.status(409).json({ message: 'You do not have this book.' });
});

const Wish = z.object({
  words: z.array(z.string().trim().min(2).max(40)).min(1).max(6),
  most_pages: z.number().int().min(10).max(5000).nullable(),
});

const WISH = `Turn what somebody would like to read into words that may stand in a title or an author's name.
"Something short with sea monsters" becomes
{ "words": ["sea", "monster", "kraken", "whale",], "most_pages": 150, }`;

app.post('/wishes', upTo(30), async (req, res) => {
  const { text } = z.object({ text: z.string().trim().min(3).max(300) }).parse(req.body);
  const answer = await openai.responses.parse({
    model: READER_MODEL,
    instructions: WISH,
    input: text,
    text: { format: zodTextFormat(Wish, 'wish') },
    max_output_tokens: 300,
  });
  const wish = answer.output_parsed;
  if (!wish) return void res.json([]);
  const { rows } = await db.query(
    `SELECT id, title, author, pages, shelf FROM books
      WHERE lent_to IS NULL AND ($2::int IS NULL OR pages <= $2)
        AND EXISTS (SELECT 1 FROM unnest($1::text[]) AS word
                     WHERE strpos(lower(title || ' ' || author), lower(word)) > 0)
      ORDER BY id DESC LIMIT 20`,
    [wish.words, wish.most_pages],
  );
  res.json(rows);
});

app.use((error: unknown, req: Request, res: Response, next: NextFunction) => {
  if (res.headersSent) return next(error);
  if (error instanceof ZodError) {
    return void res.status(400).json({ message: 'Please check what you entered.' });
  }
  console.error(req.method, req.path, error instanceof Error ? error.name : 'unknown error');
  res.status(500).json({ message: 'That did not work. Please try again.' });
});

app.listen(Number(process.env.PORT ?? 8080));
