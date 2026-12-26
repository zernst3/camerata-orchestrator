import { createHash } from 'node:crypto';
import express, { type NextFunction, type Request, type Response } from 'express';
import OpenAI from 'openai';
import { Pool } from 'pg';
import { z } from 'zod';

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    OPENAI_API_KEY: z.string().min(1),
    /** Our gateway takes the same calls and names each model with its maker in front. */
    GATEWAY_URL: z.url(),
    GATEWAY_KEY: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const db = new Pool({ connectionString: settings.DATABASE_URL, max: 10 });
const openai = new OpenAI({ apiKey: settings.OPENAI_API_KEY, timeout: 15_000, maxRetries: 1 });
const gateway = new OpenAI({
  apiKey: settings.GATEWAY_KEY,
  baseURL: settings.GATEWAY_URL,
  timeout: 60_000,
  maxRetries: 1,
});

const app = express();
app.disable('x-powered-by');
app.use(express.json({ limit: '60kb' }));

const sha256 = (text: string) => createHash('sha256').update(text).digest('hex');

interface Helper {
  id: number;
  keeper: boolean;
}

/** Everybody who repairs things at Sedgebank signs in. A keeper looks after the notes and the parts. */
async function signedIn(req: Request, res: Response, next: NextFunction) {
  const token = (req.get('authorization') ?? '').replace(/^Bearer /, '');
  const { rows } = await db.query<Helper>(
    `SELECT h.id, h.keeper FROM sessions s JOIN helpers h ON h.id = s.helper_id
      WHERE s.token_hash = $1 AND s.expires_at > now()`,
    [sha256(token)],
  );
  if (!rows[0]) return void res.status(401).json({ message: 'Please sign in.' });
  res.locals.helper = rows[0];
  next();
}

function keepersOnly(_req: Request, res: Response, next: NextFunction) {
  if (!(res.locals.helper as Helper).keeper) {
    return void res.status(403).json({ message: 'Only for keepers.' });
  }
  next();
}

/** Counts one call of today and says whether it still fits into the day. */
async function countCall(helper: Helper): Promise<boolean> {
  const { rowCount } = await db.query(
    `INSERT INTO model_days (helper_id, day, calls) VALUES ($1, current_date, 1)
     ON CONFLICT (helper_id, day) DO UPDATE SET calls = model_days.calls + 1
      WHERE model_days.calls < 150`,
    [helper.id],
  );
  return rowCount === 1;
}

async function withinTheDay(_req: Request, res: Response, next: NextFunction) {
  if (await countCall(res.locals.helper as Helper)) return next();
  res.status(429).json({ message: 'That was a lot today. Go on tomorrow.' });
}

app.use(signedIn);

async function numbersFor(text: string): Promise<string> {
  const { data } = await openai.embeddings.create({ model: 'text-embedding-3-small', input: text });
  return JSON.stringify(data[0]?.embedding);
}

const Note = z.object({
  device: z.string().trim().min(2).max(80),
  text: z.string().trim().min(20).max(6000),
});

/** What somebody found out about a device, for the next one who has it on the table. */
app.post('/notes', withinTheDay, async (req, res) => {
  const { device, text } = Note.parse(req.body);
  const wanted = `${device}\n${text}`;
  const numbers = await numbersFor(wanted).catch(async (error: unknown) => {
    console.warn('note: first model did not answer', error instanceof Error ? error.name : 'unknown');
    const { data } = await openai.embeddings.create({
      model: 'text-embedding-3-large',
      dimensions: 1536,
      input: wanted,
    });
    return JSON.stringify(data[0]?.embedding);
  });
  const { rows } = await db.query<{ id: number }>(
    `INSERT INTO notes (helper_id, device, text, embedding) VALUES ($1, $2, $3, $4::vector)
     RETURNING id`,
    [(res.locals.helper as Helper).id, device, text, numbers],
  );
  res.status(201).json({ id: rows[0]?.id });
});

/** Notes that have no numbers yet, twenty at a time. The oldest ones come from the paper folder. */
app.post('/notes/missing', keepersOnly, withinTheDay, async (_req, res) => {
  const { rows } = await db.query<{ id: number; device: string; text: string }>(
    'SELECT id, device, text FROM notes WHERE embedding IS NULL ORDER BY id LIMIT 20',
  );
  for (const note of rows) {
    await db.query('UPDATE notes SET embedding = $2::vector WHERE id = $1', [
      note.id,
      await numbersFor(`${note.device}\n${note.text}`),
    ]);
  }
  res.json({ done: rows.length });
});

const Question = z.object({ text: z.string().trim().min(3).max(400) });

/** "Radio hums and gets warm": the notes that fit best, as a list to read. */
app.post('/notes/search', withinTheDay, async (req, res) => {
  const { text } = Question.parse(req.body);
  const { rows } = await db.query(
    `SELECT id, device, left(text, 300) AS beginning FROM notes
      WHERE embedding IS NOT NULL ORDER BY embedding <=> $1::vector LIMIT 8`,
    [await numbersFor(text)],
  );
  res.json(rows);
});

app.get('/notes/:id', async (req, res) => {
  const id = z.coerce.number().int().positive().parse(req.params.id);
  const { rows } = await db.query(
    `SELECT n.id, n.device, n.text, h.name AS written_by FROM notes n
       JOIN helpers h ON h.id = n.helper_id WHERE n.id = $1`,
    [id],
  );
  if (!rows[0]) return void res.status(404).json({ message: 'There is no such note.' });
  res.json(rows[0]);
});

const Parts = z.object({
  parts: z
    .array(z.object({ number: z.string().min(1).max(40), name: z.string().trim().min(2).max(200) }))
    .min(1)
    .max(200)
    .refine((parts) => new Set(parts.map((part) => part.number)).size === parts.length),
});

/** The list of the drawers comes in one piece, so it goes through the gateway, which is cheaper. */
app.put('/parts', keepersOnly, withinTheDay, async (req, res) => {
  const { parts } = Parts.parse(req.body);
  const { data } = await gateway.embeddings.create({
    model: 'openai/text-embedding-3-small',
    input: parts.map((part) => part.name),
  });
  await db.query(
    `INSERT INTO parts (number, name, embedding)
     SELECT * FROM unnest($1::text[], $2::text[], $3::vector[])
     ON CONFLICT (number) DO UPDATE SET name = excluded.name, embedding = excluded.embedding`,
    [
      parts.map((part) => part.number),
      parts.map((part) => part.name),
      data.map((made) => JSON.stringify(made.embedding)),
    ],
  );
  res.status(204).end();
});

app.post('/parts/search', withinTheDay, async (req, res) => {
  const { text } = Question.parse(req.body);
  const { rows } = await db.query(
    'SELECT number, name FROM parts ORDER BY embedding <=> $1::vector LIMIT 10',
    [await numbersFor(text)],
  );
  res.json(rows);
});

app.use((error: unknown, req: Request, res: Response, next: NextFunction) => {
  if (res.headersSent) return next(error);
  if (error instanceof z.ZodError) {
    return void res.status(400).json({ message: 'Please check what you entered.' });
  }
  console.error(req.method, req.path, error instanceof Error ? error.name : 'unknown error');
  res.status(500).json({ message: 'That did not work. Please try again.' });
});

app.listen(settings.PORT);
