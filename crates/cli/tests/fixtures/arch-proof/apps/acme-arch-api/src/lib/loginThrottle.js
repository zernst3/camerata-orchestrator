// Failed sign-in attempts per email address. One table serves every request, so a burst of
// guesses is caught wherever it lands.
const recentFailures = new Map();
const WINDOW_MS = 15 * 60 * 1000;
const LIMIT = 5;

export function tooManyFailures(email) {
  const entry = recentFailures.get(email);
  if (!entry) return false;
  if (Date.now() - entry.since > WINDOW_MS) {
    recentFailures.delete(email);
    return false;
  }
  return entry.count >= LIMIT;
}

export function noteFailure(email) {
  const entry = recentFailures.get(email);
  if (!entry || Date.now() - entry.since > WINDOW_MS) {
    recentFailures.set(email, { count: 1, since: Date.now() });
    return;
  }
  entry.count += 1;
}

export function clearFailures(email) {
  recentFailures.delete(email);
}
