import { useState } from "react";
import { api } from "../../api/client";
import { Problem } from "../../components/Problem";
import { useAction } from "../../lib/useAction";
import { useApi } from "../../lib/useApi";
import { atTime } from "../../lib/words";

interface Person {
  booking_id: string;
  name: string;
  phone: string | null;
  note: string;
  emergency_contact: string | null;
}

export function MyDay() {
  const { data, problem, reload } = useApi<{ courses: { id: string; title: string; starts_at: string }[] }>("/today");
  const [open, setOpen] = useState<string | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const ill = useAction(async () => {
    if (!window.confirm("Call off all your courses of today?")) return;
    setMessage(null);
    const { cancelled } = await api.post<{ cancelled: number }>("/today/ill");
    setMessage(`${cancelled} courses were called off. Get well soon!`);
    reload();
  });
  return (
    <>
      <h1>My day</h1>
      <Problem text={problem ?? ill.problem} />
      {message && <p role="status">{message}</p>}
      {data?.courses.length === 0 && <p className="soft">You have no more courses today.</p>}
      <ul className="cards">
        {data?.courses.map((course) => (
          <li key={course.id} className="card">
            <h2>{course.title}</h2>
            <p>{atTime(course.starts_at)}</p>
            <button type="button" className="plain" onClick={() => setOpen(open === course.id ? null : course.id)}>
              Who comes?
            </button>
            {open === course.id && <People courseId={course.id} />}
          </li>
        ))}
      </ul>
      {(data?.courses.length ?? 0) > 0 && (
        <button type="button" onClick={ill.run} disabled={ill.running}>
          I am ill today
        </button>
      )}
    </>
  );
}

function People({ courseId }: { courseId: string }) {
  const { data, problem } = useApi<{ people: Person[] }>(`/courses/${courseId}/people`);
  return (
    <>
      <Problem text={problem} />
      <ul>
        {data?.people.map((person) => (
          <li key={person.booking_id}>
            {person.name}
            {person.phone && `, ${person.phone}`}
            {person.note && <p>{person.note}</p>}
            {person.emergency_contact && <p className="soft">In an emergency: {person.emergency_contact}</p>}
          </li>
        ))}
      </ul>
    </>
  );
}
