export type Membership = 'full' | 'junior' | 'guest';

export interface Member {
  id: string;
  firstName: string;
  lastName: string;
  phone: string;
  membership: Membership;
  sailNumber: string | null;
}

export interface Entry {
  memberId: string;
  crew: number;
  note: string;
}

async function answer<T>(response: Response): Promise<T> {
  if (!response.ok) {
    throw new Error(`${response.url} answered ${response.status}`);
  }
  return (await response.json()) as T;
}

/**
 * Everybody in the club, some 1,900 people by now and more each spring. The connection on the jetty
 * is slow, so the desk loads all of them once in the morning and searches by itself.
 */
export async function allMembers(): Promise<Member[]> {
  return answer(await fetch('/api/members'));
}

/** The entries for the regatta of the day so far. */
export async function todaysEntries(): Promise<Entry[]> {
  return answer(await fetch('/api/regattas/today/entries'));
}

/** Enters a member in the regatta of the day. A second entry of the same member replaces the first. */
export async function saveEntry(entry: Entry): Promise<Entry> {
  const response = await fetch(`/api/regattas/today/entries/${entry.memberId}`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ crew: entry.crew, note: entry.note }),
  });
  return answer(response);
}
