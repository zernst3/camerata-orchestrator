"use client";

import { useActionState } from "react";

import { addShelf, joinRound } from "./actions";

interface NewShelfProps {
  used: number;
  limit: number;
}

export function NewShelf({ used, limit }: NewShelfProps) {
  const [state, submit, pending] = useActionState(addShelf, { problem: null });
  if (used >= limit) {
    return <p>Your plan holds {limit} shelves. Plus has room for 200, for 4 euros a month.</p>;
  }
  return (
    <form action={submit}>
      <label htmlFor="shelf-name">New shelf</label>
      <input id="shelf-name" name="name" maxLength={60} required />
      <button disabled={pending}>Add</button>
      <small>
        {used} of {limit}
      </small>
      {state.problem && <p role="alert">{state.problem}</p>}
    </form>
  );
}

interface JoinProps {
  roundId: string;
  open: boolean;
  seatsLeft: number;
}

export function JoinRound({ roundId, open, seatsLeft }: JoinProps) {
  const [state, submit, pending] = useActionState(joinRound, { problem: null });
  if (!open || seatsLeft <= 0) {
    return <p>{open ? "All seats are taken." : "Joining is closed."}</p>;
  }
  return (
    <form action={submit}>
      <input type="hidden" name="roundId" value={roundId} />
      <button disabled={pending}>Join, {seatsLeft} seats left</button>
      {state.problem && <p role="alert">{state.problem}</p>}
    </form>
  );
}
