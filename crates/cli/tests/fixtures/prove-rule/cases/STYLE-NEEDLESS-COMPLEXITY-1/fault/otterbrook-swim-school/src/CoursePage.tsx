import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";

interface Child {
  id: string;
  firstName: string;
  badge: "none" | "seahorse" | "bronze" | "silver";
}

interface Course {
  id: string;
  title: string;
  pool: string;
  startsAt: string;
  registrationFrom: string;
  lessons: number;
  placesLeft: number;
  neededBadge: Child["badge"];
}

interface Registration {
  courseId: string;
  childId: string;
}

const BADGES: Child["badge"][] = ["none", "seahorse", "bronze", "silver"];

const BADGE_NAMES: Record<Child["badge"], string> = {
  none: "no badge",
  seahorse: "Seahorse",
  bronze: "Bronze",
  silver: "Silver",
};

const day = new Intl.DateTimeFormat("en-GB", { dateStyle: "full", timeZone: "Europe/London" });
const time = new Intl.DateTimeFormat("en-GB", { timeStyle: "short", timeZone: "Europe/London" });

async function readJson<T>(path: string, init?: RequestInit): Promise<T> {
  const answer = await fetch(path, { credentials: "same-origin", ...init });
  if (!answer.ok) {
    const body = (await answer.json().catch(() => null)) as { error?: string } | null;
    throw new Error(body?.error ?? "The swim school can't be reached right now.");
  }
  return (await answer.json()) as T;
}

function useCourse(courseId: string) {
  return useQuery({
    queryKey: ["courses", courseId],
    queryFn: ({ signal }) =>
      readJson<Course>(`/api/courses/${encodeURIComponent(courseId)}`, { signal }),
  });
}

function useFamily() {
  return useQuery({
    queryKey: ["family"],
    queryFn: ({ signal }) =>
      readJson<{ children: Child[]; registrations: Registration[] }>("/api/family", { signal }),
  });
}

/** The server refuses a second registration of the same child for the same course. */
function useRegister(courseId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (childId: string) =>
      readJson<Registration>(`/api/courses/${encodeURIComponent(courseId)}/registrations`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ childId }),
      }),
    onSuccess: () =>
      Promise.all([
        client.invalidateQueries({ queryKey: ["courses", courseId] }),
        client.invalidateQueries({ queryKey: ["family"] }),
      ]),
  });
}

function hasBadge(child: Child, needed: Child["badge"]): boolean {
  return BADGES.indexOf(child.badge) >= BADGES.indexOf(needed);
}

function CourseFacts({ course }: { course: Course }) {
  const start = new Date(course.startsAt);
  return (
    <dl className="course-facts">
      <dt>Pool</dt>
      <dd>{course.pool}</dd>
      <dt>First lesson</dt>
      <dd>
        {day.format(start)}, {time.format(start)}
      </dd>
      <dt>Lessons</dt>
      <dd>{course.lessons}</dd>
      <dt>Needed badge</dt>
      <dd>{BADGE_NAMES[course.neededBadge]}</dd>
    </dl>
  );
}

function RegistrationForm({
  course,
  swimmers,
  registrations,
}: {
  course: Course;
  swimmers: Child[];
  registrations: Registration[];
}) {
  const [childId, setChildId] = useState("");
  const register = useRegister(course.id);

  const registered = new Set(
    registrations.filter((r) => r.courseId === course.id).map((r) => r.childId),
  );
  const child = swimmers.find((c) => c.id === childId);
  const full = course.placesLeft === 0;

  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        if (child) register.mutate(child.id, { onSuccess: () => setChildId("") });
      }}
    >
      <label htmlFor="child">Who would like to swim?</label>
      <select id="child" value={childId} onChange={(event) => setChildId(event.target.value)}>
        <option value="">Choose a child</option>
        {swimmers.map((c) => (
          <option key={c.id} value={c.id} disabled={registered.has(c.id)}>
            {c.firstName}
            {registered.has(c.id) ? " (registered)" : ""}
          </option>
        ))}
      </select>
      {!child ? (
        <p>Choose a child to see whether the course fits.</p>
      ) : (
        <p>
          {hasBadge(child, course.neededBadge)
            ? `${child.firstName} can join this course.`
            : `${child.firstName} needs the badge ${BADGE_NAMES[course.neededBadge]} first.`}
        </p>
      )}
      <button
        type="submit"
        disabled={
          full || register.isPending || !child || !hasBadge(child, course.neededBadge)
        }
      >
        {full ? "Course is full" : "Register"}
      </button>
      {register.isError && <p role="alert">{register.error.message}</p>}
      {register.isSuccess && <p role="status">The registration is saved.</p>}
    </form>
  );
}

export function CoursePage({ courseId }: { courseId: string }) {
  const course = useCourse(courseId);
  const family = useFamily();

  if (course.isPending || family.isPending) {
    return <p>Loading the course…</p>;
  }
  if (course.isError || family.isError) {
    return <p role="alert">The course can&apos;t be shown right now. Please try again.</p>;
  }

  const opens = new Date(course.data.registrationFrom);
  const notYetOpen = opens.getTime() > Date.now();

  return (
    <main>
      <h1>{course.data.title}</h1>
      <CourseFacts course={course.data} />
      <section aria-labelledby="registration">
        <h2 id="registration">Registration</h2>
        {!notYetOpen ? (
          <RegistrationForm
            course={course.data}
            swimmers={family.data.children}
            registrations={family.data.registrations}
          />
        ) : (
          <p>
            Registration opens on {day.format(opens)} at {time.format(opens)}.
          </p>
        )}
      </section>
      <p>{course.data.placesLeft} places are left.</p>
    </main>
  );
}
