"use client";

import { type SubmitEvent, useEffect, useState } from "react";

import { idToken, signInAgain } from "@/lib/session";

interface Entry {
  id: string;
  day: string;
  minutes: number;
  reason: string;
}

/** The storage service takes a file at an address that the API has signed for this one upload. */
async function uploadNote(address: string, note: File): Promise<void> {
  const answer = await fetch(address, {
    method: "PUT",
    headers: { "Content-Type": note.type },
    body: note,
  });
  if (!answer.ok) {
    throw new Error(`upload: ${answer.status}`);
  }
}

function hours(minutes: number): string {
  return `${Math.floor(minutes / 60)}:${String(minutes % 60).padStart(2, "0")}`;
}

async function loadEntries(signal: AbortSignal): Promise<Entry[]> {
  const answer = await fetch(`${process.env.NEXT_PUBLIC_API_URL}/timesheet`, {
    headers: { Authorization: `Bearer ${await idToken()}` },
    signal,
  });
  if (answer.status === 401) return signInAgain();
  if (!answer.ok) {
    throw new Error(`timesheet: ${answer.status}`);
  }
  return answer.json();
}

/** Enters extra time. With a note of the doctor the API answers with an address for the file. */
async function addEntry(form: FormData, note: File | undefined): Promise<void> {
  const answer = await fetch(`${process.env.NEXT_PUBLIC_API_URL}/timesheet`, {
    headers: { Authorization: `Bearer ${await idToken()}`, "Content-Type": "application/json" },
    method: "POST",
    body: JSON.stringify({
      day: form.get("day"),
      minutes: Number(form.get("minutes")),
      reason: form.get("reason"),
      noteType: note?.type,
    }),
  });
  if (answer.status === 401) return signInAgain();
  if (!answer.ok) {
    throw new Error(`entry: ${answer.status}`);
  }
  const { uploadTo }: { uploadTo?: string } = await answer.json();
  if (note && uploadTo) {
    await uploadNote(uploadTo, note);
  }
}

export default function TimesheetPage() {
  const [entries, setEntries] = useState<Entry[]>([]);
  const [loads, setLoads] = useState(0);
  const [sending, setSending] = useState(false);
  const [problem, setProblem] = useState("");

  useEffect(() => {
    const stop = new AbortController();
    loadEntries(stop.signal).then(setEntries, () => {
      if (!stop.signal.aborted) setProblem("Your hours could not be loaded.");
    });
    return () => stop.abort();
  }, [loads]);

  async function send(event: SubmitEvent<HTMLFormElement>) {
    event.preventDefault();
    const element = event.currentTarget;
    const form = new FormData(element);
    const file = form.get("note");
    setSending(true);
    setProblem("");
    try {
      await addEntry(form, file instanceof File && file.size > 0 ? file : undefined);
      element.reset();
    } catch {
      setProblem("Something went wrong. Please check the list before you send it again.");
    } finally {
      setSending(false);
      setLoads((n) => n + 1);
    }
  }

  return (
    <>
      <h1>My hours</h1>
      {problem && <p role="alert">{problem}</p>}
      <ul>
        {entries.map((entry) => (
          <li key={entry.id}>
            {entry.day}: {hours(entry.minutes)}, {entry.reason}
          </li>
        ))}
      </ul>
      <form onSubmit={send}>
        <label>
          Day <input type="date" name="day" required />
        </label>
        <label>
          Minutes <input type="number" name="minutes" min={15} max={720} step={15} required />
        </label>
        <label>
          Reason <input name="reason" maxLength={200} required />
        </label>
        <label>
          Note of the doctor <input type="file" name="note" accept="application/pdf,image/jpeg" />
        </label>
        <button disabled={sending}>Enter</button>
      </form>
    </>
  );
}
