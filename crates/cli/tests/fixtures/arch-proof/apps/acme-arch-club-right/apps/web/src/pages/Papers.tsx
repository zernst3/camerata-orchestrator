import { useState, type FormEvent } from "react";
import { api } from "../api/client";
import { Problem } from "../components/Problem";
import { useMe } from "../lib/me";
import { useAction } from "../lib/useAction";
import { useApi } from "../lib/useApi";
import { onDay } from "../lib/words";

interface Paper {
  id: string;
  title: string;
  file_name: string;
  created_at: string;
  added_by: string;
}

export function Papers() {
  const { me } = useMe();
  const [words, setWords] = useState("");
  const [asked, setAsked] = useState("");
  const { data, problem, reload } = useApi<{ papers: Paper[] }>(`/papers?q=${encodeURIComponent(asked)}`);

  function search(event: FormEvent) {
    event.preventDefault();
    setAsked(words);
  }

  return (
    <>
      <h1>Papers</h1>
      <form role="search" onSubmit={search}>
        <label>
          Find a paper
          <input value={words} onChange={(event) => setWords(event.target.value)} />
        </label>
      </form>
      <Problem text={problem} />
      <ul>
        {data?.papers.map((paper) => (
          <li key={paper.id}>
            <a href={`/api/papers/${paper.id}/file`} download={paper.file_name}>
              {paper.title}
            </a>
            <span className="soft">
              {" "}
              from {paper.added_by}, {onDay(paper.created_at)}
            </span>
          </li>
        ))}
      </ul>
      {me.role !== "member" && <AddPaper onAdded={reload} />}
    </>
  );
}

function AddPaper({ onAdded }: { onAdded: () => void }) {
  const [title, setTitle] = useState("");
  const [shelf, setShelf] = useState("");
  const [paper, setPaper] = useState<File | null>(null);
  const add = useAction(async () => {
    if (!paper) return;
    const form = new FormData();
    form.set("title", title);
    form.set("shelf", shelf || paper.name);
    form.set("paper", paper);
    await api.post("/papers", form);
    setTitle("");
    setShelf("");
    onAdded();
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void add.run();
  }

  return (
    <form onSubmit={submit}>
      <h2>Add a paper</h2>
      <label>
        Title
        <input required maxLength={160} value={title} onChange={(event) => setTitle(event.target.value)} />
      </label>
      <label>
        File
        <input type="file" required onChange={(event) => setPaper(event.target.files?.[0] ?? null)} />
      </label>
      <label>
        Its name on the shelf, if it should have another one
        <input maxLength={120} value={shelf} onChange={(event) => setShelf(event.target.value)} />
      </label>
      <Problem text={add.problem} />
      <button type="submit" disabled={add.running}>
        Add
      </button>
    </form>
  );
}
