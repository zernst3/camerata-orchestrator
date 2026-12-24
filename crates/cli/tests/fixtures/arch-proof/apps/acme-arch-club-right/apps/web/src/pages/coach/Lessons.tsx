import { api } from "../../api/client";
import { Problem } from "../../components/Problem";
import { useAction } from "../../lib/useAction";
import { useApi } from "../../lib/useApi";

export function Lessons() {
  const { data, problem, reload } = useApi<{ lessons: { id: string; wish: string; name: string }[] }>("/lessons/asked");
  const answer = useAction(async (id: string, word: "accept" | "decline") => {
    await api.post(`/lessons/${id}/${word}`);
    reload();
  });
  return (
    <>
      <h1>Lessons</h1>
      <Problem text={problem ?? answer.problem} />
      {data?.lessons.length === 0 && <p className="soft">Nobody has asked for a lesson.</p>}
      <ul className="cards">
        {data?.lessons.map((lesson) => (
          <li key={lesson.id} className="card">
            <h2>{lesson.name}</h2>
            <p>{lesson.wish}</p>
            <button type="button" disabled={answer.running} onClick={() => void answer.run(lesson.id, "accept")}>
              I have time
            </button>
            <button
              type="button"
              className="plain"
              disabled={answer.running}
              onClick={() => void answer.run(lesson.id, "decline")}
            >
              Not now
            </button>
          </li>
        ))}
      </ul>
    </>
  );
}
