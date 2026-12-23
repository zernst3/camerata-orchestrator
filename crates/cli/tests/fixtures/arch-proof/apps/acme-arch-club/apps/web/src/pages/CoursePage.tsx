import { useState, type FormEvent } from "react";
import { useNavigate, useParams } from "react-router-dom";
import { api } from "../api/client";
import { Problem } from "../components/Problem";
import { useAction } from "../lib/useAction";
import { useApi } from "../lib/useApi";
import { atTime, euros } from "../lib/words";

interface Course {
  id: string;
  title: string;
  summary: string;
  price_cents: number;
  starts_at: string;
  status: string;
  coach: string | null;
  free: number;
}

/** The page behind a link such as /courses/4b1c..., also from a mail or a message. */
export function CoursePage() {
  const { id = "" } = useParams();
  const { data: course, problem } = useApi<Course>(`/courses/${encodeURIComponent(id)}`);

  if (problem) return <Problem text={problem} />;
  if (!course) return <p className="soft">One moment...</p>;
  return (
    <article>
      <h1>{course.title}</h1>
      <p>{course.summary}</p>
      <p className="soft">
        {atTime(course.starts_at)}
        {course.coach ? ` with ${course.coach}` : ""}
      </p>
      <p>
        {euros(course.price_cents)}, {course.free > 0 ? `${course.free} seats free` : "no seat free"}
      </p>
      {course.status !== "open" && <p>This course can no longer be booked.</p>}
      {course.status === "open" && course.free > 0 && <BookingForm courseId={course.id} />}
      {course.status === "open" && course.free <= 0 && <WaitingButton courseId={course.id} />}
    </article>
  );
}

function BookingForm({ courseId }: { courseId: string }) {
  const navigate = useNavigate();
  const [note, setNote] = useState("");
  const [contact, setContact] = useState("");
  const book = useAction(async () => {
    await api.post("/bookings", { courseId, note, emergencyContact: contact.trim() || undefined });
    navigate("/account/bookings");
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void book.run();
  }

  return (
    <form onSubmit={submit}>
      <label>
        Anything the coach should know
        <textarea maxLength={500} value={note} onChange={(event) => setNote(event.target.value)} />
      </label>
      <label>
        Whom do we call in an emergency? Name and phone
        <input maxLength={120} value={contact} onChange={(event) => setContact(event.target.value)} />
      </label>
      <Problem text={book.problem} />
      <button type="submit" disabled={book.running}>
        Reserve my seat
      </button>
    </form>
  );
}

function WaitingButton({ courseId }: { courseId: string }) {
  const [on, setOn] = useState(false);
  const wait = useAction(async () => {
    await api.post("/bookings/waiting", { courseId });
    setOn(true);
  });
  if (on) return <p role="status">You are on the waiting list. We write to you when a seat is free.</p>;
  return (
    <>
      <Problem text={wait.problem} />
      <button type="button" onClick={wait.run} disabled={wait.running}>
        Put me on the waiting list
      </button>
    </>
  );
}
