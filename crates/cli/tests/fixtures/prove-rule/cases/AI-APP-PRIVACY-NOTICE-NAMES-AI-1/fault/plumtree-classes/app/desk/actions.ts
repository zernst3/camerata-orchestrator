"use server";

import { createHash } from "node:crypto";

import { revalidatePath } from "next/cache";
import { cookies } from "next/headers";
import { redirect } from "next/navigation";
import pg from "pg";
import { z } from "zod";

import { describeCourse, digestMessages, type LearnerMessage } from "@/lib/writing";

export type Written = {
  text?: string;
  problem?: "course" | "nothing-new" | "tomorrow" | "no-answer";
};

const connectionString = process.env.DATABASE_URL;
if (!connectionString) {
  throw new Error("DATABASE_URL is missing");
}
const pool = new pg.Pool({ connectionString, max: 10 });
pool.on("error", (error) => console.error("lost a database connection", error.name));

type Teacher = { id: string; name: string };

/** The teacher who is signed in. Everybody else is sent to the sign in page. */
async function signedInTeacher(): Promise<Teacher> {
  const token = (await cookies()).get("plumtree_session")?.value ?? "";
  const found = await pool.query<Teacher>(
    `SELECT t.id, t.name FROM sessions s JOIN teachers t ON t.id = s.teacher_id
      WHERE s.token_hash = $1 AND s.expires_at > now()`,
    [createHash("sha256").update(token).digest("hex")],
  );
  return found.rows[0] ?? redirect("/sign-in");
}

/** Takes one from the texts a teacher may have written today, and says whether one was left. */
async function takeText(teacher: Teacher): Promise<boolean> {
  const taken = await pool.query(
    `INSERT INTO text_days (teacher_id, day, texts) VALUES ($1, current_date, 1)
     ON CONFLICT (teacher_id, day) DO UPDATE SET texts = text_days.texts + 1
      WHERE text_days.texts < 30 RETURNING texts`,
    [teacher.id],
  );
  return taken.rowCount === 1;
}

async function courseOf(teacher: Teacher, id: unknown) {
  const courseId = z.uuid().safeParse(id);
  if (!courseId.success) {
    return undefined;
  }
  const found = await pool.query<{ id: string; title: string; topics: string[] }>(
    "SELECT id, title, topics FROM courses WHERE id = $1 AND teacher_id = $2",
    [courseId.data, teacher.id],
  );
  return found.rows[0];
}

/** Writes the lines for the programme. The teacher changes them before they are printed. */
export async function draftProgramme(courseId: string): Promise<Written> {
  const teacher = await signedInTeacher();
  const course = await courseOf(teacher, courseId);
  if (!course) {
    return { problem: "course" };
  }
  if (!(await takeText(teacher))) {
    return { problem: "tomorrow" };
  }
  const text = await describeCourse(course.title, course.topics);
  if (!text) {
    return { problem: "no-answer" };
  }
  await pool.query("UPDATE courses SET programme_draft = $2 WHERE id = $1", [course.id, text]);
  revalidatePath("/desk");
  return { text };
}

/** The button "Before class" on the desk of a teacher. */
export async function readBeforeClass(courseId: string): Promise<Written> {
  const teacher = await signedInTeacher();
  const course = await courseOf(teacher, courseId);
  if (!course) {
    return { problem: "course" };
  }
  const found = await pool.query<LearnerMessage>(
    `SELECT l.name AS from, m.text,
            to_char(m.sent_at AT TIME ZONE 'Europe/London', 'Dy HH24:MI') AS sent
       FROM messages m JOIN learners l ON l.id = m.learner_id
      WHERE m.course_id = $1 AND m.sent_at > now() - interval '7 days'
      ORDER BY m.sent_at DESC LIMIT 60`,
    [course.id],
  );
  if (found.rows.length === 0) {
    return { problem: "nothing-new" };
  }
  if (!(await takeText(teacher))) {
    return { problem: "tomorrow" };
  }
  found.rows.reverse();
  const text = await digestMessages(course.title, found.rows);
  return text ? { text } : { problem: "no-answer" };
}
