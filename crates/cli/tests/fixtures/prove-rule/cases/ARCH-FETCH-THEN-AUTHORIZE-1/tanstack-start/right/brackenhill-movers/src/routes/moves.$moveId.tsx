import { createFileRoute, useRouter } from "@tanstack/react-router";
import { useServerFn } from "@tanstack/react-start";
import { useState } from "react";

import { addBox, callOffMove, movePlan } from "../server/moves.functions";

export const Route = createFileRoute("/moves/$moveId")({
  loader: ({ params }) => movePlan({ data: { moveId: params.moveId } }),
  errorComponent: () => <p role="alert">Your move could not be loaded. Are you signed in?</p>,
  notFoundComponent: () => <p>We don't know this move.</p>,
  component: MovePage,
});

const rooms = ["kitchen", "living room", "bedroom", "bathroom", "cellar", "garage"] as const;

function MovePage() {
  const { plan, boxes } = Route.useLoaderData();
  const callOff = useServerFn(callOffMove);
  const add = useServerFn(addBox);
  const router = useRouter();
  const [room, setRoom] = useState<(typeof rooms)[number]>("kitchen");
  const [label, setLabel] = useState("");
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState("");

  async function run(work: () => Promise<string>) {
    setBusy(true);
    try {
      setNotice(await work());
      await router.invalidate();
    } catch {
      setNotice("That did not work. Please try again.");
    } finally {
      setBusy(false);
    }
  }

  return (
    <main>
      <h1>Move {plan.reference}</h1>
      <p role="status">{notice}</p>
      <dl>
        <dt>Day</dt>
        <dd>{plan.moving_on}</dd>
        <dt>From</dt>
        <dd>{plan.from_address}</dd>
        <dt>To</dt>
        <dd>{plan.to_address}</dd>
        <dt>Contact</dt>
        <dd>
          {plan.contact_name}, {plan.contact_phone}
        </dd>
        <dt>Keys</dt>
        <dd>{plan.key_notes}</dd>
      </dl>
      <ul>
        {boxes.map((box) => (
          <li key={box.room}>
            {box.count} for the {box.room}
          </li>
        ))}
      </ul>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          void run(async () => {
            await add({ data: { moveId: plan.id, room, label } });
            setLabel("");
            return "The box is on the list.";
          });
        }}
      >
        <select value={room} onChange={(event) => setRoom(event.target.value as typeof room)}>
          {rooms.map((name) => (
            <option key={name}>{name}</option>
          ))}
        </select>
        <input value={label} maxLength={60} required onChange={(event) => setLabel(event.target.value)} />
        <button disabled={busy}>Add box</button>
      </form>
      {plan.status === "booked" && (
        <button
          disabled={busy}
          onClick={() =>
            void run(async () => {
              const { calledOff } = await callOff({ data: { moveId: plan.id } });
              return calledOff ? "Your move is called off." : "It is too late to call this move off.";
            })
          }
        >
          Call off
        </button>
      )}
    </main>
  );
}
