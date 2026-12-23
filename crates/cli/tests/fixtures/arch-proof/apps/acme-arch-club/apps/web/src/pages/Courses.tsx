import { useState } from "react";
import { Link } from "react-router-dom";
import { Problem } from "../components/Problem";
import { ALL_COURSES, matches, type CourseFilter, type CourseLine } from "../lib/course-filter";
import { useApi } from "../lib/useApi";
import { atTime, euros } from "../lib/words";

const DAYS = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

export function Courses() {
  const [page, setPage] = useState(1);
  const { data, problem } = useApi<{ courses: CourseLine[]; more: boolean }>(`/courses?page=${page}`);
  const [filter, setFilter] = useState<CourseFilter>(ALL_COURSES);

  function change(part: Partial<CourseFilter>) {
    setFilter({ ...Object.assign(ALL_COURSES, filter, part) });
  }

  const shown = data?.courses.filter((course) => matches(course, filter)) ?? [];

  return (
    <>
      <h1>Courses</h1>
      <form>
        <label>
          Day
          <select value={filter.day} onChange={(event) => change({ day: event.target.value })}>
            <option value="">Every day</option>
            {DAYS.map((name, n) => (
              <option key={name} value={n}>
                {name}
              </option>
            ))}
          </select>
        </label>
        <label>
          Costs at most, in euros
          <input
            type="number"
            min={0}
            value={filter.most ?? ""}
            onChange={(event) => change({ most: event.target.value === "" ? null : Number(event.target.value) })}
          />
        </label>
        <label>
          <input
            type="checkbox"
            checked={filter.onlyFree}
            onChange={(event) => change({ onlyFree: event.target.checked })}
          />
          Only courses with a free seat
        </label>
      </form>

      <Problem text={problem} />
      {data && shown.length === 0 && <p className="soft">No course on this page fits.</p>}
      <ul className="cards">
        {shown.map((course) => (
          <li key={course.id} className="card">
            <h2>
              <Link to={`/courses/${course.id}`}>{course.title}</Link>
            </h2>
            <p>{course.summary}</p>
            <p className="soft">
              {atTime(course.starts_at)}
              {course.coach ? ` with ${course.coach}` : ""}
            </p>
            <p>
              {euros(course.price_cents)}, {Math.max(course.seats - course.taken, 0)} seats free
            </p>
          </li>
        ))}
      </ul>
      <button type="button" className="plain" disabled={page === 1} onClick={() => setPage(page - 1)}>
        Earlier
      </button>
      <button type="button" className="plain" disabled={!data?.more} onClick={() => setPage(page + 1)}>
        Later
      </button>
    </>
  );
}
