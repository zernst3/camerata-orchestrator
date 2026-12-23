import { Link, useParams } from "react-router-dom";
import { Problem } from "../components/Problem";
import { useApi } from "../lib/useApi";

export function Handbook() {
  const { slug } = useParams();
  const list = useApi<{ pages: { slug: string; title: string }[] }>("/handbook");
  const page = useApi<{ title: string; body: string }>(slug ? `/handbook/${encodeURIComponent(slug)}` : null);
  return (
    <>
      <h1>Handbook</h1>
      <Problem text={list.problem ?? page.problem} />
      <nav aria-label="Pages of the handbook">
        <ul>
          {list.data?.pages.map((entry) => (
            <li key={entry.slug}>
              <Link to={`/handbook/${entry.slug}`}>{entry.title}</Link>
            </li>
          ))}
        </ul>
      </nav>
      {slug && page.data && (
        <article>
          <h2>{page.data.title}</h2>
          {page.data.body.split(/\n{2,}/).map((text, n) => (
            <p key={n}>{text}</p>
          ))}
        </article>
      )}
    </>
  );
}
