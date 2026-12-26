import { createHash, createHmac, timingSafeEqual } from 'node:crypto';
import Fastify, { type FastifyRequest } from 'fastify';
import { Pool, type PoolClient } from 'pg';
import { z } from 'zod';

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    /** The machines sign what they send with this. It is set in the panel of their maker. */
    MACHINE_SECRET: z.string().min(32),
    /** The scheduler of our host sends this with each call. */
    TIMER_SECRET: z.string().min(32),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const db = new Pool({ connectionString: settings.DATABASE_URL, max: 10 });
const app = Fastify({ logger: { redact: ['req.headers.authorization'] }, bodyLimit: 32_768 });

class Refused extends Error {
  constructor(
    readonly status: number,
    message: string,
  ) {
    super(message);
  }
}

app.setErrorHandler((error, req, reply) => {
  if (error instanceof Refused) return reply.code(error.status).send({ message: error.message });
  if (error instanceof z.ZodError) return reply.code(400).send({ message: 'Please check your entries.' });
  const status = (error as { statusCode?: number }).statusCode ?? 500;
  if (status < 500) return reply.code(status).send({ message: 'This request could not be read.' });
  req.log.error({ name: (error as Error).name, code: (error as { code?: string }).code }, 'failed');
  return reply.code(500).send({ message: 'That did not work. Please try again.' });
});

const sha256 = (text: string) => createHash('sha256').update(text).digest();

async function resident(req: FastifyRequest): Promise<{ id: number; house_id: number }> {
  const token = (req.headers.authorization ?? '').replace(/^Bearer /, '');
  const { rows } = await db.query<{ id: number; house_id: number }>(
    `SELECT r.id, r.house_id FROM sessions s JOIN residents r ON r.id = s.resident_id
      WHERE s.token_hash = $1 AND s.expires_at > now()`,
    [sha256(token).toString('hex')],
  );
  if (!rows[0]) throw new Refused(401, 'Please sign in.');
  return rows[0];
}

/** Which washers and dryers of the house are free. */
app.get('/machines', async (req) => {
  const { house_id } = await resident(req);
  const { rows } = await db.query(
    `SELECT id, name, kind, state, ends_at FROM machines WHERE house_id = $1 ORDER BY name LIMIT 40`,
    [house_id],
  );
  return rows;
});

const Id = z.coerce.number().int().positive();

/** Remembers who wants to hear about it when a machine is done. The app asks for these each minute. */
app.post('/machines/:id/watch', async (req, reply) => {
  const { id, house_id } = await resident(req);
  const { rowCount } = await db.query(
    `INSERT INTO watches (machine_id, resident_id)
     SELECT m.id, $2 FROM machines m WHERE m.id = $1 AND m.house_id = $3 AND m.state = 'running'
     ON CONFLICT (machine_id, resident_id) DO NOTHING`,
    [Id.parse((req.params as { id: string }).id), id, house_id],
  );
  if (rowCount !== 1) throw new Refused(409, 'This machine is not running, or it is on your list.');
  return reply.code(201).send({ watching: true });
});

app.get('/watches', async (req) => {
  const { id } = await resident(req);
  const { rows } = await db.query(
    `SELECT m.id, m.name, m.state, m.ends_at FROM watches w JOIN machines m ON m.id = w.machine_id
      WHERE w.resident_id = $1 ORDER BY m.name LIMIT 40`,
    [id],
  );
  return rows;
});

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

const Report = z.object({
  id: z.uuid(),
  machine: z.string().min(4).max(40),
  state: z.enum(['free', 'running', 'done', 'broken']),
  ends_at: z.iso.datetime().nullable(),
  sent_at: z.iso.datetime(),
});

/** The machines report each change. The signature covers the bytes of the body and the time. */
app.register(async (machines) => {
  machines.removeContentTypeParser('application/json');
  machines.addContentTypeParser('application/json', { parseAs: 'buffer' }, (_req, body, done) =>
    done(null, body),
  );

  machines.post('/machine-reports', async (req, reply) => {
    const time = String(req.headers['x-machine-time'] ?? '');
    const sent = Buffer.from(String(req.headers['x-machine-signature'] ?? ''), 'hex');
    const body = Buffer.isBuffer(req.body) ? req.body : Buffer.alloc(0);
    const signed = createHmac('sha256', settings.MACHINE_SECRET).update(`${time}.`).update(body).digest();
    if (sent.length !== signed.length || !timingSafeEqual(sent, signed)) {
      throw new Refused(401, 'The signature does not fit.');
    }
    if (!(Math.abs(Date.now() / 1000 - Number(time)) < 300)) throw new Refused(401, 'This report is old.');

    const report = Report.parse(JSON.parse(body.toString('utf8')));
    await together(async (client) => {
      const first = await client.query(
        'INSERT INTO machine_reports (id) VALUES ($1) ON CONFLICT (id) DO NOTHING',
        [report.id],
      );
      if (first.rowCount !== 1) return;
      await client.query(
        `UPDATE machines SET state = $2, ends_at = $3, reported_at = $4
          WHERE serial = $1 AND (reported_at IS NULL OR reported_at < $4)`,
        [report.machine, report.state, report.ends_at, report.sent_at],
      );
    });
    return reply.code(204).send();
  });
});

/** Called at three in the morning: forgets old reports and the watches of machines that are free. */
app.post('/timer/tidy-up', async (req) => {
  const sent = (req.headers.authorization ?? '').replace(/^Bearer /, '');
  if (!timingSafeEqual(sha256(sent), sha256(settings.TIMER_SECRET))) {
    throw new Refused(401, 'Only for the timer.');
  }
  return together(async (client) => {
    const reports = await client.query(
      `DELETE FROM machine_reports WHERE received_at < now() - interval '14 days'`,
    );
    const watches = await client.query(
      `DELETE FROM watches w USING machines m WHERE m.id = w.machine_id AND m.state = 'free'`,
    );
    return { reports: reports.rowCount, watches: watches.rowCount };
  });
});

await app.listen({ port: settings.PORT, host: '0.0.0.0' });
