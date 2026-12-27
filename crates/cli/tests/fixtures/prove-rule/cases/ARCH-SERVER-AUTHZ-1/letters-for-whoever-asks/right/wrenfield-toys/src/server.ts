import { createHash, timingSafeEqual } from 'node:crypto';
import express, { type NextFunction, type Request, type Response } from 'express';
import { Pool } from 'pg';
import { z } from 'zod';

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    /** The scales at the desk send this when they have weighed a box. */
    STOCK_KEY: z.string().min(32),
    /** The computer at the desk sends this when it fetches the letters. */
    LETTERS_KEY: z.string().min(32),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const LOANS_AT_ONCE = 4;
const WEEKS = 3;

const db = new Pool({ connectionString: settings.DATABASE_URL, max: 10 });
const app = express();
app.disable('x-powered-by');
app.use(express.json({ limit: '20kb' }));

const sha256 = (text: string) => createHash('sha256').update(text).digest();
const same = (sent: string, right: string) => timingSafeEqual(sha256(sent), sha256(right));

async function signedIn(req: Request, res: Response, next: NextFunction) {
  const token = (req.get('authorization') ?? '').replace(/^Bearer /, '');
  const { rows } = await db.query<{ family_id: number }>(
    'SELECT family_id FROM sessions WHERE token_hash = $1 AND expires_at > now()',
    [sha256(token).toString('hex')],
  );
  if (!rows[0]) return void res.status(401).json({ message: 'Please sign in.' });
  res.locals.family = rows[0].family_id;
  res.set('cache-control', 'private, no-store');
  next();
}

/** What stands on the shelves. The page shows it to everybody. */
app.get('/toys', async (req, res) => {
  const { from } = z.object({ from: z.coerce.number().int().min(0).default(0) }).parse(req.query);
  const { rows } = await db.query(
    `SELECT id, name, from_age, pieces, on_loan FROM toys
      WHERE id > $1 AND NOT retired ORDER BY id LIMIT 60`,
    [from],
  );
  res.json(rows);
});

const Id = z.coerce.number().int().positive();

/** Takes a toy home. The row of the family is held, so that two requests are counted one by one. */
app.post('/toys/:id/loans', signedIn, async (req, res) => {
  const toy = Id.parse(req.params.id);
  const client = await db.connect();
  try {
    await client.query('BEGIN');
    await client.query('SELECT 1 FROM families WHERE id = $1 FOR UPDATE', [res.locals.family]);
    const { rows } = await client.query<{ id: number; due_on: string }>(
      `WITH taken AS (
         UPDATE toys SET on_loan = true
          WHERE id = $1 AND NOT on_loan AND NOT retired
            AND (SELECT count(*) FROM loans WHERE family_id = $2 AND back_on IS NULL) < $3
          RETURNING id
       )
       INSERT INTO loans (toy_id, family_id, due_on)
       SELECT id, $2, current_date + $4 * 7 FROM taken RETURNING id, due_on::text`,
      [toy, res.locals.family, LOANS_AT_ONCE, WEEKS],
    );
    await client.query('COMMIT');
    if (!rows[0]) {
      return void res
        .status(409)
        .json({ message: `This toy is out, or you have ${LOANS_AT_ONCE} toys at home.` });
    }
    res.status(201).json(rows[0]);
  } catch (error) {
    await client.query('ROLLBACK');
    throw error;
  } finally {
    client.release();
  }
});

app.get('/loans', signedIn, async (_req, res) => {
  const { rows } = await db.query(
    `SELECT l.id, t.name, l.due_on::text FROM loans l JOIN toys t ON t.id = l.toy_id
      WHERE l.family_id = $1 AND l.back_on IS NULL ORDER BY l.due_on LIMIT 20`,
    [res.locals.family],
  );
  res.json(rows);
});

/** Two more weeks, once for each loan. */
app.post('/loans/:id/longer', signedIn, async (req, res) => {
  const { rows } = await db.query<{ due_on: string }>(
    `UPDATE loans SET due_on = due_on + 14, extended = true
      WHERE id = $1 AND family_id = $2 AND back_on IS NULL AND NOT extended RETURNING due_on::text`,
    [Id.parse(req.params.id), res.locals.family],
  );
  if (!rows[0]) return void res.status(409).json({ message: 'This loan is as long as it can be.' });
  res.json(rows[0]);
});

/** Puts a toy on the list of the family. They hear about it at the desk when it is back. */
app.put('/wishes/:toy', signedIn, async (req, res) => {
  await db.query(
    `INSERT INTO wishes (toy_id, family_id) SELECT id, $2 FROM toys WHERE id = $1 AND NOT retired
     ON CONFLICT (toy_id, family_id) DO NOTHING`,
    [Id.parse(req.params.toy), res.locals.family],
  );
  res.status(204).end();
});

const Weighed = z.object({ toy: z.number().int().positive(), grams: z.number().int().min(1).max(40_000) });

/** The scales at the desk: a box that lost weight goes to the volunteers who look for the pieces. */
app.post('/desk/weighed', async (req, res) => {
  if (!same(req.get('authorization') ?? '', `Bearer ${settings.STOCK_KEY}`)) {
    return void res.status(401).json({ message: 'Only for the scales.' });
  }
  const { toy, grams } = Weighed.parse(req.body);
  await db.query('UPDATE toys SET grams = $2, to_check = grams - $2 > 30 WHERE id = $1', [toy, grams]);
  res.status(204).end();
});

/** The computer at the desk fetches this each Monday and prints one letter for each family. */
app.get('/desk/letters', async (req, res) => {
  if (!same(req.get('authorization') ?? '', `Bearer ${settings.LETTERS_KEY}`)) {
    return void res.status(401).json({ message: 'Only for the desk.' });
  }
  const { rows } = await db.query(
    `SELECT f.name, f.street, f.postcode, f.town, f.phone,
            array_agg(t.name ORDER BY l.due_on) AS toys, min(l.due_on)::text AS since
       FROM loans l JOIN families f ON f.id = l.family_id JOIN toys t ON t.id = l.toy_id
      WHERE l.back_on IS NULL AND l.due_on < current_date - 7
      GROUP BY f.id ORDER BY f.id LIMIT 300`,
  );
  res.set('cache-control', 'no-store').json(rows);
});

app.get('/health', async (_req, res) => {
  await db.query('SELECT 1');
  res.json({ ok: true });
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
