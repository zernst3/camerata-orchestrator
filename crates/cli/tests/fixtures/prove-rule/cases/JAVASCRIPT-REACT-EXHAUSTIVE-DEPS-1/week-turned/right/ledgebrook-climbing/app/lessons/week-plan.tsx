"use client";

import { useRouter } from "next/navigation";
import { useEffect, useRef, useState } from "react";
import { z } from "zod";

/** The lessons of one climbing hall, a week at a time, with a place to book. */

const lessonList = z.array(
  z.object({
    id: z.string(),
    day: z.iso.date(),
    startsAt: z.string(),
    title: z.string(),
    teacher: z.string(),
    level: z.enum(["first steps", "lead", "bouldering"]),
    freePlaces: z.number().int().nonnegative(),
    booked: z.boolean(),
  }),
);
type Lesson = z.infer<typeof lessonList>[number];

class SignedOut extends Error {}

const WEEKDAY = new Intl.DateTimeFormat("en-GB", {
  weekday: "long",
  day: "numeric",
  month: "long",
  timeZone: "UTC",
});

/** Moves a date such as 2026-11-02 by whole days. */
function plusDays(date: string, days: number): string {
  const moved = new Date(`${date}T00:00:00Z`);
  moved.setUTCDate(moved.getUTCDate() + days);
  return moved.toISOString().slice(0, 10);
}

function dayLabel(date: string): string {
  return WEEKDAY.format(new Date(`${date}T00:00:00Z`));
}

async function readWeek(hallId: string, monday: string, signal: AbortSignal): Promise<Lesson[]> {
  const query = new URLSearchParams({ hall: hallId, from: monday });
  const answer = await fetch(`/api/lessons?${query}`, { signal });
  if (answer.status === 401) {
    throw new SignedOut();
  }
  if (!answer.ok) {
    throw new Error(`the lessons could not be read: ${answer.status}`);
  }
  return lessonList.parse(await answer.json());
}

async function sendBooking(lessonId: string): Promise<boolean> {
  const answer = await fetch(`/api/lessons/${encodeURIComponent(lessonId)}/booking`, {
    method: "PUT",
  });
  if (answer.status === 409) {
    return false;
  }
  if (!answer.ok) {
    throw new Error(`the place was not booked: ${answer.status}`);
  }
  return true;
}

function LessonRow({ lesson, onBook }: { lesson: Lesson; onBook: (id: string) => Promise<void> }) {
  const [sending, setSending] = useState(false);

  async function book() {
    setSending(true);
    await onBook(lesson.id);
    setSending(false);
  }

  return (
    <li>
      <span>
        {lesson.startsAt} {lesson.title} with {lesson.teacher}
      </span>
      {lesson.booked ? (
        <strong>You are in</strong>
      ) : (
        <button type="button" onClick={book} disabled={sending || lesson.freePlaces === 0}>
          {lesson.freePlaces === 0 ? "Full" : `Book, ${lesson.freePlaces} left`}
        </button>
      )}
    </li>
  );
}

type Props = {
  hallId: string;
  hallName: string;
  firstMonday: string;
  startInSearch: boolean;
};

export function WeekPlan({ hallId, hallName, firstMonday, startInSearch }: Props) {
  const router = useRouter();
  const [monday, setMonday] = useState(firstMonday);
  const [week, setWeek] = useState<{ monday: string; lessons: Lesson[] }>();
  const [wanted, setWanted] = useState("");
  const [problem, setProblem] = useState("");
  const searchField = useRef<HTMLInputElement>(null);

  useEffect(() => {
    const leaving = new AbortController();
    readWeek(hallId, monday, leaving.signal)
      .then((lessons) => {
        setWeek({ monday, lessons });
        setProblem("");
      })
      .catch((error: unknown) => {
        if (leaving.signal.aborted) {
          return;
        }
        if (error instanceof SignedOut) {
          router.replace("/sign-in");
        } else {
          setProblem("The lessons could not be loaded. Please try again in a moment.");
        }
      });
    return () => leaving.abort();
  }, [hallId, monday, router]);

  async function book(lessonId: string) {
    try {
      const booked = await sendBooking(lessonId);
      setWeek(
        (shown) =>
          shown && {
            ...shown,
            lessons: shown.lessons.map((lesson) =>
              lesson.id === lessonId
                ? { ...lesson, booked, freePlaces: booked ? lesson.freePlaces - 1 : 0 }
                : lesson,
            ),
          },
      );
      setProblem(booked ? "" : "Somebody was faster. This lesson is full now.");
    } catch {
      setProblem("The place was not booked. Please try again.");
    }
  }

  // The start page links here with "find a lesson". Only the value at the opening counts: a later
  // one would take the cursor away from somebody who is typing elsewhere.
  useEffect(() => {
    if (startInSearch) {
      searchField.current?.focus();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const loaded = week?.monday === monday;
  const search = wanted.trim().toLowerCase();
  const found = (week?.lessons ?? []).filter(
    (lesson) =>
      lesson.title.toLowerCase().includes(search) || lesson.teacher.toLowerCase().includes(search),
  );
  const days = loaded ? Array.from({ length: 7 }, (_, n) => plusDays(monday, n)) : [];

  return (
    <main>
      <h1>Lessons at {hallName}</h1>
      <nav aria-label="Week">
        <button type="button" onClick={() => setMonday(plusDays(monday, -7))}>
          Week before
        </button>
        <span>From {dayLabel(monday)}</span>
        <button type="button" onClick={() => setMonday(plusDays(monday, 7))}>
          Next week
        </button>
      </nav>
      <label>
        Find a lesson or a teacher
        <input ref={searchField} value={wanted} onChange={(e) => setWanted(e.target.value)} />
      </label>
      {problem && <p role="alert">{problem}</p>}
      {!loaded && !problem && <p role="status">Loading the week</p>}
      {days.map((day) => {
        const onThisDay = found.filter((lesson) => lesson.day === day);
        return (
          <section key={day}>
            <h2>{dayLabel(day)}</h2>
            {onThisDay.length === 0 && <p>No lessons.</p>}
            <ul>
              {onThisDay.map((lesson) => (
                <LessonRow key={lesson.id} lesson={lesson} onBook={book} />
              ))}
            </ul>
          </section>
        );
      })}
    </main>
  );
}
