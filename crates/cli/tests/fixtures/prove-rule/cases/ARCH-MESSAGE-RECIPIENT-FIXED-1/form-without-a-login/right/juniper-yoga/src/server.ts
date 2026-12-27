import { createHash, randomBytes } from 'node:crypto';
import express, { type NextFunction, type Request, type Response } from 'express';
import { Pool } from 'pg';
import { z } from 'zod';

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    RESEND_API_KEY: z.string().min(1),
    MAIL_FROM: z.string().min(3),
    PAGE_ADDRESS: z.url(),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const db = new Pool({ connectionString: settings.DATABASE_URL, max: 10 });
const app = express();
app.disable('x-powered-by');
app.use(express.json({ limit: '30kb' }));

const sha256 = (text: string) => createHash('sha256').update(text).digest('hex');

interface Mail {
  to: string;
  subject: string;
  text: string;
  reply_to?: string;
}

async function send(mail: Mail): Promise<void> {
  const answer = await fetch('https://api.resend.com/emails', {
    method: 'POST',
    headers: {
      authorization: `Bearer ${settings.RESEND_API_KEY}`,
      'content-type': 'application/json',
    },
    body: JSON.stringify({ from: settings.MAIL_FROM, ...mail }),
    signal: AbortSignal.timeout(10_000),
  });
  if (!answer.ok) throw new Error(`the mail service answered ${answer.status}`);
}

async function signedIn(req: Request, res: Response, next: NextFunction) {
  const token = /(?:^|; )__Host-session=([^;]+)/.exec(req.headers.cookie ?? '')?.[1] ?? '';
  const { rows } = await db.query<{ person_id: number }>(
    'SELECT person_id FROM sessions WHERE token_hash = $1 AND expires_at > now()',
    [sha256(token)],
  );
  if (!rows[0]) return void res.status(401).json({ message: 'Please sign in.' });
  res.locals.person = rows[0].person_id;
  res.set('cache-control', 'private, no-store');
  next();
}

const Email = z.string().trim().toLowerCase().max(254).pipe(z.email());

/** Everybody can have an account: whoever opens the link in the email is signed in. */
app.post('/sign-in', async (req, res) => {
  const { email } = z.object({ email: Email }).parse(req.body);
  const token = randomBytes(32).toString('base64url');
  const { rowCount } = await db.query(
    `INSERT INTO sign_in_links (email, token_hash, sent_at, expires_at)
     VALUES ($1, $2, now(), now() + interval '20 minutes')
     ON CONFLICT (email) DO UPDATE
       SET token_hash = excluded.token_hash, sent_at = now(), expires_at = excluded.expires_at
       WHERE sign_in_links.sent_at < now() - interval '2 minutes'`,
    [email, sha256(token)],
  );
  if (rowCount === 1) {
    await send({
      to: email,
      subject: 'Your link to Juniper Yoga',
      text: `Open this link to sign in. It works for 20 minutes.\n\n${settings.PAGE_ADDRESS}/welcome#${token}`,
    });
  }
  res.status(202).json({ message: 'Please look into your mailbox.' });
});

/** The welcome page sends the token from its address when the person presses the button. */
app.post('/sessions', async (req, res) => {
  const { token } = z.object({ token: z.string().min(20).max(100) }).parse(req.body);
  const session = randomBytes(32).toString('base64url');
  const { rowCount } = await db.query(
    `WITH link AS (
       DELETE FROM sign_in_links WHERE token_hash = $1 AND expires_at > now() RETURNING email
     ), person AS (
       INSERT INTO people (email) SELECT email FROM link
       ON CONFLICT (email) DO UPDATE SET last_sign_in = now() RETURNING id
     )
     INSERT INTO sessions (token_hash, person_id, expires_at)
     SELECT $2, id, now() + interval '30 days' FROM person`,
    [sha256(token), sha256(session)],
  );
  if (rowCount !== 1) return void res.status(401).json({ message: 'This link is too old.' });
  res.cookie('__Host-session', session, {
    httpOnly: true,
    secure: true,
    sameSite: 'lax',
    path: '/',
    maxAge: 30 * 86_400_000,
  });
  res.status(204).end();
});

app.get('/teachers', async (_req, res) => {
  const { rows } = await db.query('SELECT id, name, about FROM teachers ORDER BY name LIMIT 50');
  res.json(rows);
});

app.get('/classes', async (_req, res) => {
  const { rows } = await db.query(
    `SELECT c.id, c.title, c.starts_at, t.name AS teacher FROM classes c
       JOIN teachers t ON t.id = c.teacher_id
      WHERE c.starts_at BETWEEN now() AND now() + interval '14 days' ORDER BY c.starts_at LIMIT 100`,
  );
  res.json(rows);
});

/** A star on a class, so that it stands at the top of the person's own week. */
app.put('/classes/:id/star', signedIn, async (req, res) => {
  const id = z.coerce.number().int().positive().parse(req.params.id);
  await db.query(
    `INSERT INTO stars (class_id, person_id) SELECT id, $2 FROM classes WHERE id = $1
     ON CONFLICT (class_id, person_id) DO NOTHING`,
    [id, res.locals.person],
  );
  res.status(204).end();
});

const Message = z.object({
  teacher: z.number().int().positive(),
  email: Email,
  text: z.string().trim().min(10).max(3000),
});

/** The form on the page of each teacher. */
app.post('/messages', async (req, res) => {
  const { teacher, email, text } = Message.parse(req.body);
  const { rows } = await db.query<{ email: string }>('SELECT email FROM teachers WHERE id = $1', [teacher]);
  if (!rows[0]) return void res.status(404).json({ message: 'There is no such teacher.' });
  await send({ to: rows[0].email, reply_to: email, subject: 'A message from the Juniper Yoga page', text });
  res.status(202).json({ message: 'Your message is on its way.' });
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
