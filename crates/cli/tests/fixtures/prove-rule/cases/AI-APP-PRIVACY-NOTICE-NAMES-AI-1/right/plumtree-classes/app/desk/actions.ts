"use server";

import { revalidatePath } from "next/cache";
import { z } from "zod";

import { pool, signedInTeacher, takeText, type Teacher } from "@/lib/session";
import { describeCourse, digestMessages, type LearnerMessage } from "@/lib/writing";

export type Written = { text?: string; problem?: "course" | "nothing-new" | "tomorrow" | "no-answer" };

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
    `SELECT l.name AS from, to_char(m.sent_at, 'Dy HH24:MI') AS sent, m.text
       FROM messages m JOIN learners l ON l.id = m.learner_id
      WHERE m.course_id = $1 AND m.sent_at > now() - interval '7 days'
      ORDER BY m.sent_at LIMIT 60`,
    [course.id],
  );
  if (found.rows.length === 0) {
    return { problem: "nothing-new" };
  }
  if (!(await takeText(teacher))) {
    return { problem: "tomorrow" };
  }
  const text = await digestMessages(course.title, found.rows);
  return text ? { text } : { problem: "no-answer" };
}
