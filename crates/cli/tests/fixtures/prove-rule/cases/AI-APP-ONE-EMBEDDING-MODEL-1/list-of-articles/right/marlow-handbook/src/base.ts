import { createHash } from 'node:crypto';
import type { NextFunction, Request, Response } from 'express';
import OpenAI from 'openai';
import { Pool } from 'pg';

function setting(name: string): string {
  const value = process.env[name];
  if (!value) throw new Error(`${name} is not set`);
  return value;
}

export const db = new Pool({ connectionString: setting('DATABASE_URL'), max: 10 });
export const openai = new OpenAI({
  apiKey: setting('OPENAI_API_KEY'),
  timeout: 20_000,
  maxRetries: 1,
});
export const ANSWER_MODEL = setting('ANSWER_MODEL');
export const EMBEDDING = { model: 'text-embedding-3-large', dimensions: 1536 };

export interface Mechanic {
  id: number;
  editor: boolean;
}

/** Everybody who works at Marlow Cycles signs in; the handbook is for all of them. */
export async function signedIn(req: Request, res: Response, next: NextFunction) {
  const token = (req.get('authorization') ?? '').replace(/^Bearer /, '');
  const { rows } = await db.query<Mechanic>(
    `SELECT m.id, m.editor FROM sessions s JOIN mechanics m ON m.id = s.mechanic_id
      WHERE s.token_hash = $1 AND s.expires_at > now()`,
    [createHash('sha256').update(token).digest('hex')],
  );
  if (!rows[0]) return void res.status(401).json({ message: 'Please sign in.' });
  res.locals.mechanic = rows[0];
  next();
}

export function editorsOnly(_req: Request, res: Response, next: NextFunction) {
  const mechanic = res.locals.mechanic as Mechanic;
  if (!mechanic.editor) return void res.status(403).json({ message: 'Only for editors.' });
  next();
}

/** Counts one question of today and says whether it still fits into the day. */
export async function countQuestion(mechanic: Mechanic): Promise<boolean> {
  const { rowCount } = await db.query(
    `INSERT INTO question_days (mechanic_id, day, questions) VALUES ($1, current_date, 1)
     ON CONFLICT (mechanic_id, day) DO UPDATE SET questions = question_days.questions + 1
      WHERE question_days.questions < 120`,
    [mechanic.id],
  );
  return rowCount === 1;
}
