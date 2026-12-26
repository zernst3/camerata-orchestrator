import { createHash } from 'node:crypto';
import { serve } from '@hono/node-server';
import { type Context, Hono } from 'hono';
import { bodyLimit } from 'hono/body-limit';
import { HTTPException } from 'hono/http-exception';
import { Pool } from 'pg';
import { z } from 'zod';

const settings = z
  .object({ DATABASE_URL: z.string().min(1), PORT: z.coerce.number().int().default(8080) })
  .parse(process.env);

const db = new Pool({ connectionString: settings.DATABASE_URL, max: 10 });
const app = new Hono();

interface Runner {
  id: number;
  handle: string;
  role: 'runner' | 'marshal' | 'admin';
}

async function visitor(c: Context): Promise<Runner | undefined> {
  const token = (c.req.header('authorization') ?? '').replace(/^Bearer /, '');
  if (!token) return undefined;
  const { rows } = await db.query<Runner>(
    `SELECT r.id, r.handle, r.role FROM sessions s JOIN runners r ON r.id = s.runner_id
      WHERE s.token_hash = $1 AND s.expires_at > now()`,
    [createHash('sha256').update(token).digest('hex')],
  );
  return rows[0];
}

async function signedIn(c: Context): Promise<Runner> {
  const runner = await visitor(c);
  if (!runner) throw new HTTPException(401, { message: 'Please sign in.' });
  return runner;
}

app.use(bodyLimit({ maxSize: 32 * 1024 }));

app.onError((error, c) => {
  if (error instanceof HTTPException) return c.json({ message: error.message }, error.status);
  if (error instanceof z.ZodError || error instanceof SyntaxError) {
    return c.json({ message: 'Please check what you entered.' }, 400);
  }
  console.error(c.req.method, error.name);
  return c.json({ message: 'That did not work. Please try again.' }, 500);
});

const Handle = z.string().regex(/^[a-z0-9-]{3,30}$/);
const Id = z.coerce.number().int().positive();

/** The page of a runner, which anybody can open from a list of results. */
app.get('/runners/:handle', async (c) => {
  const { rows } = await db.query(
    `SELECT handle, name, club, role, joined_on FROM runners WHERE handle = $1 AND NOT hidden`,
    [Handle.parse(c.req.param('handle'))],
  );
  if (!rows[0]) throw new HTTPException(404, { message: 'There is no such runner.' });
  const results = await db.query(
    `SELECT f.name AS fell_run, f.held_on, r.place, r.seconds FROM results r
       JOIN fell_runs f ON f.id = r.fell_run_id JOIN runners n ON n.id = r.runner_id
      WHERE n.handle = $1 ORDER BY f.held_on DESC LIMIT 50`,
    [rows[0].handle],
  );
  return c.json({ ...rows[0], results: results.rows });
});

const Profile = z.object({
  name: z.string().trim().min(2).max(80),
  club: z.string().trim().max(80).nullable(),
  hidden: z.boolean(),
});

app.put('/me', async (c) => {
  const runner = await signedIn(c);
  const { name, club, hidden } = Profile.parse(await c.req.json());
  await db.query('UPDATE runners SET name = $2, club = $3, hidden = $4 WHERE id = $1', [
    runner.id,
    name,
    club,
    hidden,
  ]);
  return c.body(null, 204);
});

/** What the app shows at the top of each page, with the links that fit the person. */
app.get('/me', async (c) => {
  const runner = await signedIn(c);
  c.header('cache-control', 'private, no-store');
  return c.json({ handle: runner.handle, role: runner.role });
});

/** The marshals answer questions about a course. A badge beside their name says so. */
app.get('/courses/:id/questions', async (c) => {
  const { rows } = await db.query(
    `SELECT q.id, q.text, q.asked_at, r.name, r.role = 'marshal' AS marshal
       FROM questions q JOIN runners r ON r.id = q.runner_id
      WHERE q.course_id = $1 AND NOT r.hidden ORDER BY q.id DESC LIMIT 100`,
    [Id.parse(c.req.param('id'))],
  );
  return c.json(rows);
});

const Question = z.object({ text: z.string().trim().min(5).max(1500) });

app.post('/courses/:id/questions', async (c) => {
  const runner = await signedIn(c);
  const { text } = Question.parse(await c.req.json());
  const { rows } = await db.query(
    `INSERT INTO questions (course_id, runner_id, text)
     SELECT k.id, $2, $3 FROM courses k WHERE k.id = $1 RETURNING id`,
    [Id.parse(c.req.param('id')), runner.id, text],
  );
  if (!rows[0]) throw new HTTPException(404, { message: 'There is no such course.' });
  return c.json(rows[0], 201);
});

/** An admin takes a question off the page. */
app.delete('/questions/:id', async (c) => {
  const runner = await signedIn(c);
  if (runner.role !== 'admin') throw new HTTPException(403, { message: 'Only for admins.' });
  const { rowCount } = await db.query('DELETE FROM questions WHERE id = $1', [
    Id.parse(c.req.param('id')),
  ]);
  if (rowCount === 0) throw new HTTPException(404, { message: 'There is no such question.' });
  return c.body(null, 204);
});

const Page = z.object({ before: z.iso.date().default('9999-12-31') });

app.get('/fell-runs', async (c) => {
  const { before } = Page.parse(c.req.query());
  const { rows } = await db.query(
    `SELECT id, name, held_on, kilometres, climb_metres FROM fell_runs
      WHERE held_on < $1 ORDER BY held_on DESC, id DESC LIMIT 40`,
    [before],
  );
  return c.json(rows);
});

/** Tells the organisers how many people to expect. */
app.put('/fell-runs/:id/coming', async (c) => {
  const runner = await signedIn(c);
  const { rowCount } = await db.query(
    `INSERT INTO starters (fell_run_id, runner_id)
     SELECT f.id, $2 FROM fell_runs f WHERE f.id = $1 AND f.held_on >= current_date
     ON CONFLICT (fell_run_id, runner_id) DO UPDATE SET runner_id = excluded.runner_id`,
    [Id.parse(c.req.param('id')), runner.id],
  );
  if (rowCount === 0) throw new HTTPException(409, { message: 'This run is over.' });
  return c.body(null, 204);
});

serve({ fetch: app.fetch, port: settings.PORT });
