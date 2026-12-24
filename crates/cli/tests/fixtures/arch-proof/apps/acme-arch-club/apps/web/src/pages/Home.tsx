import { useState, type FormEvent } from "react";
import { Link } from "react-router-dom";
import { Problem } from "../components/Problem";
import { ALL_COURSES, matches, type CourseLine } from "../lib/course-filter";
import { useMe } from "../lib/me";
import { useApi } from "../lib/useApi";
import { atTime, euros } from "../lib/words";

interface Start {
  next: { id: string; title: string; starts_at: string }[];
  popular: { id: string; title: string; starts_at: string; price_cents: number; booked: number }[];
}

export function Home() {
  const { me } = useMe();
  const start = useApi<Start>("/courses/home");
  const list = useApi<{ courses: CourseLine[] }>("/courses");
  const [words, setWords] = useState("");
  const [asked, setAsked] = useState<string | null>(null);
  const hits = useApi<{ courses: { id: string; title: string; starts_at: string }[] }>(
    asked ? `/search?q=${encodeURIComponent(asked)}` : null,
  );

  function search(event: FormEvent) {
    event.preventDefault();
    setAsked(words.trim().length >= 2 ? words.trim() : null);
  }

  const courses = list.data?.courses.filter((course) => matches(course, ALL_COURSES)) ?? [];

  return (
    <>
      <h1>Hello {me.name}</h1>
      <form role="search" onSubmit={search}>
        <label>
          Find a course
          <input value={words} onChange={(event) => setWords(event.target.value)} />
        </label>
        <button type="submit">Search</button>
      </form>
      <Problem text={hits.problem} />
      {hits.data && asked && (
        <ul>
          {hits.data.courses.map((course) => (
            <li key={course.id}>
              <Link to={`/courses/${course.id}`}>{course.title}</Link>, {atTime(course.starts_at)}
            </li>
          ))}
          {hits.data.courses.length === 0 && <li className="soft">Nothing found.</li>}
        </ul>
      )}

      <Problem text={start.problem} />
      {start.data && (
        <>
          <h2>Coming up</h2>
          <ul className="cards">
            {start.data.next.map((course) => (
              <li key={course.id} className="card">
                <Link to={`/courses/${course.id}`}>{course.title}</Link>
                <p className="soft">{atTime(course.starts_at)}</p>
              </li>
            ))}
          </ul>
          <h2>What everybody books</h2>
          <ol>
            {start.data.popular.map((course) => (
              <li key={course.id}>
                <Link to={`/courses/${course.id}`}>{course.title}</Link>, {course.booked} seats,{" "}
                {euros(course.price_cents)}
              </li>
            ))}
          </ol>
        </>
      )}

      <h2>All courses of the coming weeks</h2>
      <Problem text={list.problem} />
      <p>
        There are {courses.length} on the first page. <Link to="/courses">See them all</Link>
      </p>
    </>
  );
}
