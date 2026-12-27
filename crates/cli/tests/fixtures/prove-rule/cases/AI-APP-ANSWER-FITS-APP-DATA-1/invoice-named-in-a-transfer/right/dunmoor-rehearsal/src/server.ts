import { createHash } from 'node:crypto';
import express, { type NextFunction, type Request, type Response } from 'express';
import OpenAI from 'openai';
import { zodTextFormat } from 'openai/helpers/zod';
import { Pool, type PoolClient } from 'pg';
import { z } from 'zod';

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    OPENAI_API_KEY: z.string().min(1),
    READER_MODEL: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const db = new Pool({ connectionString: settings.DATABASE_URL, max: 10 });
const openai = new OpenAI({ apiKey: settings.OPENAI_API_KEY, timeout: 30_000, maxRetries: 1 });
const app = express();
app.disable('x-powered-by');
app.use(express.json({ limit: '200kb' }));

const sha256 = (text: string) => createHash('sha256').update(text).digest('hex');

/** Only the two people in the office have an account here. Bands get a code for the door. */
async function office(req: Request, res: Response, next: NextFunction) {
  const token = (req.get('authorization') ?? '').replace(/^Bearer /, '');
  const { rows } = await db.query<{ person_id: number }>(
    'SELECT person_id FROM office_sessions WHERE token_hash = $1 AND expires_at > now()',
    [sha256(token)],
  );
  if (!rows[0]) return void res.status(401).json({ message: 'Please sign in.' });
  res.locals.person = rows[0].person_id;
  res.set('cache-control', 'private, no-store');
  next();
}

async function together<T>(work: (client: PoolClient) => Promise<T>): Promise<T> {
  const client = await db.connect();
  try {
    await client.query('BEGIN');
    const result = await work(client);
    await client.query('COMMIT');
    return result;
  } catch (error) {
    await client.query('ROLLBACK');
    throw error;
  } finally {
    client.release();
  }
}

/** Each day has a budget for the model, so that a wrong upload can't use up the month. */
async function countReading(lines: number): Promise<boolean> {
  const { rowCount } = await db.query(
    `INSERT INTO reading_days (day, lines) VALUES (current_date, $1)
     ON CONFLICT (day) DO UPDATE SET lines = reading_days.lines + $1
      WHERE reading_days.lines + $1 <= 600`,
    [lines],
  );
  return rowCount === 1;
}

const Statement = z.object({
  transfers: z
    .array(
      z.object({
        reference: z.string().min(4).max(40),
        booked_on: z.iso.date(),
        amount_cents: z.number().int().positive(),
        text: z.string().max(280),
      }),
    )
    .min(1)
    .max(60),
});
type Transfer = z.infer<typeof Statement>['transfers'][number];

const Named = z.object({ invoice: z.string().regex(/^R-\d{5}$/).nullable() });

/** People write "R 20417 Feb thanks!!" or "invoice no 20417, drums". */
async function invoiceIn(text: string): Promise<string | null> {
  const answer = await openai.responses.parse({
    model: settings.READER_MODEL,
    max_output_tokens: 300,
    instructions:
      'The input is the text of a bank transfer to a rehearsal studio. Give the number of the ' +
      'invoice it pays, written as R- and five digits, or null when it names none.',
    input: text,
    text: { format: zodTextFormat(Named, 'named_invoice') },
  });
  return answer.output_parsed?.invoice ?? null;
}

/** A paid invoice opens the room: the code for the door works until the end of the month it is for. */
async function settle(transfer: Transfer, invoice: string): Promise<boolean> {
  return together(async (client) => {
    const { rows } = await client.query<{ id: number; band_id: number; until: string }>(
      `UPDATE invoices SET paid_on = $2, paid_by = $3
        WHERE number = $1 AND amount_cents = $4 AND paid_on IS NULL
        RETURNING id, band_id, until::text`,
      [invoice, transfer.booked_on, transfer.reference, transfer.amount_cents],
    );
    if (!rows[0]) return false;
    await client.query('UPDATE bands SET door_open_until = $2 WHERE id = $1', [
      rows[0].band_id,
      rows[0].until,
    ]);
    return true;
  });
}

/** The office uploads the statement of the bank. What can't be matched stays on a list for them. */
app.post('/office/statements', office, async (req, res) => {
  const { transfers } = Statement.parse(req.body);
  if (!(await countReading(transfers.length))) {
    return void res.status(429).json({ message: 'That was a lot today. Go on tomorrow.' });
  }
  let settled = 0;
  for (const transfer of transfers) {
    const { rowCount } = await db.query(
      `INSERT INTO transfers (reference, booked_on, amount_cents, text) VALUES ($1, $2, $3, $4)
       ON CONFLICT (reference) DO NOTHING`,
      [transfer.reference, transfer.booked_on, transfer.amount_cents, transfer.text],
    );
    if (rowCount !== 1) continue;
    const invoice = await invoiceIn(transfer.text);
    if (invoice && (await settle(transfer, invoice))) settled += 1;
    else await db.query('UPDATE transfers SET to_look_at = true WHERE reference = $1', [transfer.reference]);
  }
  res.status(201).json({ settled });
});

app.get('/office/transfers', office, async (_req, res) => {
  const { rows } = await db.query(
    `SELECT reference, booked_on::text, amount_cents, text FROM transfers
      WHERE to_look_at ORDER BY booked_on LIMIT 100`,
  );
  res.json(rows);
});

const Letter = z.object({ text: z.string().trim().min(10).max(6000) });
const Wish = z.object({
  band_name: z.string().max(80).nullable(),
  weekday: z.enum(['mon', 'tue', 'wed', 'thu', 'fri', 'sat', 'sun']).nullable(),
  starts_at: z.string().regex(/^\d\d:\d\d$/).nullable(),
});

/** Fills in the form for a new time from a letter. The office reads it and presses "Save". */
app.post('/office/wishes/draft', office, async (req, res) => {
  const { text } = Letter.parse(req.body);
  if (!(await countReading(5))) {
    return void res.status(429).json({ message: 'That was a lot today. Go on tomorrow.' });
  }
  const answer = await openai.responses.parse({
    model: settings.READER_MODEL,
    max_output_tokens: 400,
    instructions: 'A band writes to a rehearsal studio. Which band, weekday and time do they ask for?',
    input: text,
    text: { format: zodTextFormat(Wish, 'wish') },
  });
  if (!answer.output_parsed) return void res.status(502).json({ message: 'Please fill it in by hand.' });
  res.json(answer.output_parsed);
});

const Slot = z.object({
  band: z.number().int().positive(),
  weekday: z.enum(['mon', 'tue', 'wed', 'thu', 'fri', 'sat', 'sun']),
  starts_at: z.string().regex(/^([01]\d|2[0-3]):[0-5]\d$/),
});

app.post('/office/slots', office, async (req, res) => {
  const { band, weekday, starts_at } = Slot.parse(req.body);
  const { rowCount } = await db.query(
    `INSERT INTO slots (band_id, weekday, starts_at) VALUES ($1, $2, $3)
     ON CONFLICT (weekday, starts_at) DO NOTHING`,
    [band, weekday, starts_at],
  );
  if (rowCount !== 1) return void res.status(409).json({ message: 'This time is taken.' });
  res.status(201).json({ saved: true });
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
