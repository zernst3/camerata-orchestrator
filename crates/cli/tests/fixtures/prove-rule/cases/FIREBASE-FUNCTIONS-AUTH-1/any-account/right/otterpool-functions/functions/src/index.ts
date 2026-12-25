/** The server side of the Otterpool swimming school: courses, places and the lessons by the pool. */
import { initializeApp } from "firebase-admin/app";
import { FieldValue, getFirestore, Timestamp } from "firebase-admin/firestore";
import { getMessaging } from "firebase-admin/messaging";
import { setGlobalOptions } from "firebase-functions";
import { error, info } from "firebase-functions/logger";
import { HttpsError, onCall } from "firebase-functions/https";
import { onSchedule } from "firebase-functions/scheduler";
import { z } from "zod";

initializeApp();
setGlobalOptions({ region: "europe-west3", maxInstances: 10 });

const db = getFirestore();
const courses = db.collection("courses");
const enrolments = db.collection("enrolments");
const lessons = db.collection("lessons");

type Course = { title: string; level: string; startsOn: Timestamp; places: number; taken: number };

type Enrolment = {
  courseId: string;
  guardianId: string;
  childName: string;
  birthYear: number;
  emergencyPhone: string;
  healthNote: string;
};

const id = z.string().regex(/^[A-Za-z0-9_-]{1,64}$/);

function read<T>(shape: z.ZodType<T>, data: unknown): T {
  const form = shape.safeParse(data);
  if (!form.success) {
    throw new HttpsError("invalid-argument", "Something in the form is missing.");
  }
  return form.data;
}

export const giveUpPlace = onCall(async (request) => {
  const guardianId = request.auth?.uid;
  if (!guardianId) {
    throw new HttpsError("unauthenticated", "Please sign in to give up a place.");
  }
  const { enrolmentId } = read(z.object({ enrolmentId: id }), request.data);
  await db.runTransaction(async (step) => {
    const found = await step.get(enrolments.doc(enrolmentId));
    const enrolment = found.data() as Enrolment | undefined;
    if (!enrolment || enrolment.guardianId !== guardianId) {
      throw new HttpsError("not-found", "There is no such enrolment.");
    }
    step.update(courses.doc(enrolment.courseId), { taken: FieldValue.increment(-1) });
    step.delete(found.ref);
  });
  return { status: "given up" };
});

/** Tells families the day before that their course begins. */
export const remindFamilies = onSchedule(
  { schedule: "every day 17:00", timeZone: "Europe/Berlin" },
  async () => {
    const from = Timestamp.now();
    const until = Timestamp.fromMillis(from.toMillis() + 24 * 60 * 60 * 1000);
    const starting = await courses
      .where("startsOn", ">", from)
      .where("startsOn", "<=", until)
      .get();
    for (const course of starting.docs) {
      try {
        await getMessaging().send({
          topic: `course-${course.id}`,
          notification: {
            title: "Swimming starts tomorrow",
            body: `${(course.data() as Course).title}: please be at the pool ten minutes early.`,
          },
        });
      } catch (problem) {
        error("reminder not sent", { course: course.id, problem });
      }
    }
    info("reminders sent", { courses: starting.size });
  },
);

/** The trainer's tablet opens the lesson of the day and gets the list for the edge of the pool. */
export const startLesson = onCall(async (request) => {
  if (request.auth?.token.trainer !== true) {
    throw new HttpsError("permission-denied", "Only trainers start a lesson.");
  }
  const { courseId, day } = read(z.object({ courseId: id, day: z.iso.date() }), request.data);
  const [course, enrolled] = await Promise.all([
    courses.doc(courseId).get(),
    enrolments.where("courseId", "==", courseId).orderBy("childName").limit(60).get(),
  ]);
  if (!course.exists) {
    throw new HttpsError("not-found", "There is no such course.");
  }
  const children = enrolled.docs.map((entry) => ({ id: entry.id, ...(entry.data() as Enrolment) }));
  await lessons.doc(`${courseId}_${day}`).set(
    {
      courseId,
      day,
      expected: children.map((child) => child.id),
      startedAt: FieldValue.serverTimestamp(),
    },
    { merge: true },
  );
  return {
    title: (course.data() as Course).title,
    children: children.map(({ id, childName, birthYear, emergencyPhone, healthNote }) => ({
      id,
      childName,
      birthYear,
      emergencyPhone,
      healthNote,
    })),
  };
});

const enrolmentForm = z.object({
  courseId: id,
  childName: z.string().trim().min(2).max(80),
  birthYear: z.number().int().min(2005).max(2026),
  emergencyPhone: z.string().regex(/^\+?[0-9 ]{6,20}$/),
  healthNote: z.string().trim().max(500),
});

export const enrolChild = onCall(async (request) => {
  const guardianId = request.auth?.uid;
  if (!guardianId) {
    throw new HttpsError("unauthenticated", "Please sign in to enrol a child.");
  }
  const form = read(enrolmentForm, request.data);
  const enrolment = enrolments.doc();
  await db.runTransaction(async (step) => {
    const course = await step.get(courses.doc(form.courseId));
    const { places, taken } = (course.data() as Course | undefined) ?? { places: 0, taken: 0 };
    if (taken >= places) {
      throw new HttpsError("failed-precondition", "This course is full.");
    }
    step.update(course.ref, { taken: FieldValue.increment(1) });
    step.create(enrolment, { ...form, guardianId, createdAt: FieldValue.serverTimestamp() });
  });
  return { enrolmentId: enrolment.id };
});

/** The front page shows this list to everyone. */
export const listCourses = onCall(async () => {
  const found = await courses
    .where("startsOn", ">", Timestamp.now())
    .orderBy("startsOn")
    .limit(40)
    .get();
  return found.docs.map((entry) => {
    const course = entry.data() as Course;
    return {
      id: entry.id,
      title: course.title,
      level: course.level,
      startsOn: course.startsOn.toDate().toISOString(),
      placesLeft: Math.max(course.places - course.taken, 0),
    };
  });
});
