import { one, query, transaction } from "../db.js";

// Failed sign-in attempts per email address, kept in the database so that every instance of
// the API counts the same attempts.
const WINDOW_MINUTES = 15;
const LIMIT = 5;

// Runs one sign in attempt with the attempts of its email locked until it ends, so guesses sent
// at once are counted one after another and none passes the limit check unseen.
export async function oneAttemptAtATime(email, attempt) {
  return transaction(async (tx) => {
    await tx.query("select pg_advisory_xact_lock(hashtext($1))", [email]);
    return attempt(tx);
  });
}

// Failures older than the window count for nothing, so each count removes those of its email:
// the table holds at most a window of failures per email.
export async function tooManyFailures(email, db = { one, query }) {
  if (db.query) {
    await db.query(
      "delete from login_failures where email = $1 and failed_at <= now() - make_interval(mins => $2)",
      [email, WINDOW_MINUTES],
    );
  }
  const row = await db.one(
    `select count(*)::int as count from login_failures
     where email = $1 and failed_at > now() - make_interval(mins => $2)`,
    [email, WINDOW_MINUTES],
  );
  return row.count >= LIMIT;
}

export async function noteFailure(email, db = { query }) {
  await db.query(
    "insert into login_failures (email) values ($1)",
    [email],
  );
}

export async function clearFailures(email, db = { query }) {
  await db.query("delete from login_failures where email = $1", [email]);
}
