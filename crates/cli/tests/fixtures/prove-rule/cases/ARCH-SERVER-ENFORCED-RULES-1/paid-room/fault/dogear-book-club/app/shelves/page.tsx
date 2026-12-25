import type { Metadata } from "next";
import { redirect } from "next/navigation";

import { nextRounds, shelfLimit, shelvesOf, signedInMember } from "@/lib/club";

import { removeShelf } from "./actions";
import { JoinRound, NewShelf } from "./forms";

export const metadata: Metadata = { title: "My shelves" };

const day = new Intl.DateTimeFormat("en-GB", {
  dateStyle: "long",
  timeZone: "Europe/Dublin",
});

export default async function ShelvesPage() {
  const member = await signedInMember();
  if (!member) {
    redirect("/sign-in");
  }
  const [shelves, rounds] = await Promise.all([shelvesOf(member), nextRounds(member)]);
  const now = new Date();
  return (
    <main>
      <h1>
        {member.name} {member.plan === "plus" && <small>Plus</small>}{" "}
        {member.host && <small>Host</small>}
      </h1>
      <section>
        <h2>Shelves</h2>
        <ul>
          {shelves.map((shelf) => (
            <li key={shelf.id}>
              <a href={`/shelves/${shelf.id}`}>{shelf.name}</a>, {shelf.books} books
              <form action={removeShelf}>
                <input type="hidden" name="shelfId" value={shelf.id} />
                <button aria-label={`Remove ${shelf.name}`}>Remove</button>
              </form>
            </li>
          ))}
        </ul>
        <NewShelf used={shelves.length} limit={shelfLimit(member)} />
      </section>
      <section>
        <h2>Next reading rounds</h2>
        {rounds.map((round) => (
          <article key={round.id}>
            <h3>{round.title}</h3>
            <p>Join until {day.format(round.joinUntil)}</p>
            {round.joined ? (
              <p>You are in.</p>
            ) : (
              <JoinRound
                roundId={round.id}
                open={round.joinUntil > now}
                seatsLeft={round.seats - round.taken}
              />
            )}
          </article>
        ))}
      </section>
    </main>
  );
}
