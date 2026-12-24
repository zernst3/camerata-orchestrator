import { Link } from "react-router-dom";
import type { components } from "../api/schema";
import { Problem } from "../components/Problem";
import { useApi } from "../lib/useApi";

export function Coaches() {
  const { data, problem } = useApi<{ coaches: components["schemas"]["CoachLine"][] }>("/coaches");
  return (
    <>
      <h1>Our coaches</h1>
      <Problem text={problem} />
      <ul className="cards">
        {data?.coaches.map((coach) => (
          <li key={coach.id} className="card">
            <h2>
              <Link to={`/coaches/${coach.id}`}>{coach.name}</Link>
            </h2>
            <p>{coach.headline}</p>
          </li>
        ))}
      </ul>
    </>
  );
}
