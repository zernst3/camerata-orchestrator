export interface DiaryEntry {
  id: string;
  writtenAt: string;
  crop: string;
  text: string;
}

export interface DiaryPage {
  entries: DiaryEntry[];
  /** Where the next older page starts, or null at the first entry of the diary. */
  olderThan: string | null;
}

export interface NewEntry {
  /** Made by the page, so that an entry that is sent twice is kept once. */
  id: string;
  crop: string;
  text: string;
}

async function ask<Answer>(path: string, init?: RequestInit): Promise<Answer> {
  const response = await fetch(`/api${path}`, {
    ...init,
    signal: init?.signal ?? AbortSignal.timeout(15_000),
  });
  if (!response.ok) {
    throw new Error(`${path} answered with ${response.status}`);
  }
  return (await response.json()) as Answer;
}

export function fetchEntries(olderThan?: string, signal?: AbortSignal): Promise<DiaryPage> {
  const search = olderThan ? `?${new URLSearchParams({ olderThan })}` : "";
  return ask<DiaryPage>(`/diary${search}`, { signal });
}

export function saveEntry(entry: NewEntry): Promise<DiaryEntry> {
  return ask<DiaryEntry>("/diary", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(entry),
  });
}

/** Sends a failure to the association's error log. It never throws. */
export function report(error: unknown): void {
  const text = error instanceof Error ? error.message : String(error);
  console.error(error);
  navigator.sendBeacon("/api/client-errors", JSON.stringify({ text }));
}
