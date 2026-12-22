import { one, query } from "../db.js";

// Failed sign-in attempts per email address, kept in the database so that every instance of
// the API counts the same attempts.
const WINDOW_MINUTES = 15;
const LIMIT = 5;

export async function tooManyFailures(email) {
  const row = await one(
    `select count(*)::int as count from login_failures
     where email = $1 and failed_at > now() - make_interval(mins => $2)`,
    [email, WINDOW_MINUTES],
  );
  return row.count >= LIMIT;
}

export async function noteFailure(email) {
  await query(
    "insert into login_failures (email) values ($1)",
    [email],
  );
}

export async function clearFailures(email) {
  await query("delete from login_failures where email = $1", [email]);
}
