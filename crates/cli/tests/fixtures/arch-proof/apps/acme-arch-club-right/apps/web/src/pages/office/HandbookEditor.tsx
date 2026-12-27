import { useState, type FormEvent } from "react";
import { api } from "../../api/client";
import { removePage, savePage } from "../../api/office";
import { Problem } from "../../components/Problem";
import { useAction } from "../../lib/useAction";
import { useApi } from "../../lib/useApi";

export function HandbookEditor() {
  const { data, problem, reload } = useApi<{ pages: { slug: string; title: string }[] }>("/handbook");
  const [slug, setSlug] = useState("");
  const [title, setTitle] = useState("");
  const [body, setBody] = useState("");
  const [saved, setSaved] = useState(false);

  const open = useAction(async (name: string) => {
    const page = await api.get<{ title: string; body: string }>(`/handbook/${name}`);
    setSlug(name);
    setTitle(page.title);
    setBody(page.body);
    setSaved(false);
  });
  const save = useAction(async () => {
    setSaved(false);
    await savePage(slug, { title, body });
    setSaved(true);
    reload();
  });
  const remove = useAction(async (name: string) => {
    if (!window.confirm(`Take the page ${name} away?`)) return;
    await removePage(name);
    reload();
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void save.run();
  }

  return (
    <>
      <h1>Pages of the handbook</h1>
      <Problem text={problem ?? open.problem ?? save.problem ?? remove.problem} />
      <ul>
        {data?.pages.map((page) => (
          <li key={page.slug}>
            {page.title}{" "}
            <button type="button" className="plain" onClick={() => void open.run(page.slug)}>
              Change
            </button>
            <button type="button" className="plain" onClick={() => void remove.run(page.slug)}>
              Take away
            </button>
          </li>
        ))}
      </ul>
      <form onSubmit={submit} onChange={() => setSaved(false)}>
        <label>
          Name in the address, such as opening-hours
          <input required pattern="[a-z0-9\-]+" value={slug} onChange={(event) => setSlug(event.target.value)} />
        </label>
        <label>
          Title
          <input required maxLength={120} value={title} onChange={(event) => setTitle(event.target.value)} />
        </label>
        <label>
          Text
          <textarea rows={16} value={body} onChange={(event) => setBody(event.target.value)} />
        </label>
        {saved && <p role="status">The page was saved.</p>}
        <button type="submit" disabled={save.running}>
          Save
        </button>
      </form>
    </>
  );
}
