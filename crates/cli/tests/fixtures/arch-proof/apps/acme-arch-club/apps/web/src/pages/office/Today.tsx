import { useState } from "react";
import { Link } from "react-router-dom";
import {
  BIRTHDAYS_PATH,
  TODAY_PATH,
  finishCourses,
  logBefore,
  writeToCourse,
  type BirthdayAnswer,
  type LogEntry,
  type TodayAnswer,
} from "../../api/office";
import { Problem } from "../../components/Problem";
import { useAction } from "../../lib/useAction";
import { useApi } from "../../lib/useApi";
import { atTime } from "../../lib/words";

export function Today() {
  const { data, problem } = useApi<TodayAnswer>(TODAY_PATH);
  const birthdays = useApi<BirthdayAnswer>(BIRTHDAYS_PATH);
  const [message, setMessage] = useState<string | null>(null);
  const finish = useAction(async () => {
    setMessage(null);
    const { finished } = await finishCourses();
    setMessage(`${finished} courses were closed.`);
  });
  const write = useAction(async (id: string) => {
    const body = window.prompt("What should the people in this course know?");
    if (!body) return;
    setMessage(null);
    const { people } = await writeToCourse(id, { subject: "News about your course", body });
    setMessage(`${people} people get your mail.`);
  });
  return (
    <>
      <h1>Today</h1>
      <Problem text={problem ?? finish.problem ?? write.problem} />
      {message && <p role="status">{message}</p>}
      {data && (
        <>
          <p>
            {data.waiting} people on waiting lists,{" "}
            <Link to="/office/invoices">{data.late_invoices} invoices are late</Link>
          </p>
          <table>
            <tbody>
              {data.courses.map((course) => (
                <tr key={course.id}>
                  <td>{atTime(course.starts_at)}</td>
                  <td>
                    <Link to={`/courses/${course.id}`}>{course.title}</Link>
                  </td>
                  <td>{course.coach}</td>
                  <td>{course.paid} paid</td>
                  <td>
                    <button type="button" className="plain" onClick={() => void write.run(course.id)}>
                      Write to them
                    </button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </>
      )}
      <button type="button" className="plain" onClick={finish.run} disabled={finish.running}>
        Close the courses that are over
      </button>
      <h2>Birthdays of the week</h2>
      <Problem text={birthdays.problem} />
      <ul>
        {birthdays.data?.people.map((person) => (
          <li key={`${person.day} ${person.name}`}>
            {person.day}: {person.name}
          </li>
        ))}
      </ul>
      <Log />
    </>
  );
}

function Log() {
  const [entries, setEntries] = useState<LogEntry[]>([]);
  const more = useAction(async () => {
    const last = entries.at(-1);
    const next = await logBefore(last ? last.id : Number.MAX_SAFE_INTEGER);
    setEntries((old) => [...old, ...next.entries]);
  });
  return (
    <>
      <h2>What was done</h2>
      <Problem text={more.problem} />
      <ul>
        {entries.map((entry) => (
          <li key={entry.id}>
            {atTime(entry.created_at)}, {entry.actor ?? "the server"}: {entry.action}
          </li>
        ))}
      </ul>
      <button type="button" className="plain" onClick={more.run} disabled={more.running}>
        {entries.length === 0 ? "Show" : "Show older ones"}
      </button>
    </>
  );
}
