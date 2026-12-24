import { useState } from "react";
import { api } from "../api/client";
import { useAction } from "../lib/useAction";
import { Problem } from "./Problem";

interface Card {
  title: string;
}

/** Shows what is behind a link, when somebody asks for it. */
export function LinkCard({ address }: { address: string }) {
  const [title, setTitle] = useState<string | null>(null);
  const look = useAction(async () => {
    const answer = await api.post<{ card: Card | null }>("/links/card", { address });
    setTitle(answer.card?.title ?? "This page doesn't say what it is.");
  });
  if (title) return <blockquote>{title}</blockquote>;
  return (
    <>
      <button type="button" className="plain" onClick={look.run} disabled={look.running}>
        What is behind this link?
      </button>
      <Problem text={look.problem} />
    </>
  );
}
