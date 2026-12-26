import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { Link, useParams } from "react-router";

import {
  boatById,
  boatsOn,
  dayAfter,
  dutiesOn,
  isDay,
  joinBoat,
  skipperById,
  tidesOn,
  today,
  type BoatOut,
  type Tide,
} from "../api";

const longDay = new Intl.DateTimeFormat("en-GB", {
  weekday: "long",
  day: "numeric",
  month: "long",
  timeZone: "UTC",
});

const clock = new Intl.DateTimeFormat("en-GB", {
  hour: "2-digit",
  minute: "2-digit",
  timeZone: "Europe/London",
});

function Loading({ what }: { what: string }) {
  return <p role="status">Fetching {what}…</p>;
}

function Problem({ what }: { what: string }) {
  return <p role="alert">We couldn't fetch {what}. Please try again in a moment.</p>;
}

/** What members see first after signing in: the tides, the boats that go out and the duties. */
export function DayPage() {
  const { day } = useParams();
  if (!isDay(day)) {
    return (
      <main>
        <h1>That isn't a day</h1>
        <Link to={`/days/${today()}`}>Go to today</Link>
      </main>
    );
  }
  return <Day key={day} day={day} />;
}

function Day({ day }: { day: string }) {
  const tides = useQuery(tidesOn(day));
  if (tides.isPending) {
    return <Loading what="the tides" />;
  }

  return (
    <main>
      <header>
        <h1>{longDay.format(new Date(`${day}T00:00:00Z`))}</h1>
        <nav aria-label="Days">
          <Link to={`/days/${dayAfter(day, -1)}`}>The day before</Link>
          <Link to={`/days/${dayAfter(day, 1)}`}>The day after</Link>
        </nav>
      </header>
      {tides.isError && <Problem what="the tides" />}
      {tides.data && <TideTable tides={tides.data} />}
      <BoatList day={day} />
    </main>
  );
}

function TideTable({ tides }: { tides: Tide[] }) {
  return (
    <section aria-labelledby="tides">
      <h2 id="tides">Tides at the harbour bar</h2>
      <ul>
        {tides.map((tide) => (
          <li key={tide.at}>
            {clock.format(new Date(tide.at))} {tide.kind} water, {tide.metres.toFixed(1)} m
          </li>
        ))}
      </ul>
    </section>
  );
}

function BoatList({ day }: { day: string }) {
  const boats = useQuery(boatsOn(day));
  const [opened, setOpened] = useState<string>();

  if (boats.isPending) {
    return <Loading what="the boats" />;
  }
  if (boats.isError) {
    return <Problem what="the boats" />;
  }
  return (
    <section aria-labelledby="boats">
      <h2 id="boats">Boats going out</h2>
      {boats.data.length === 0 && <p>No boat goes out on this day.</p>}
      <ul>
        {boats.data.map((boat) => (
          <li key={boat.id}>
            <BoatRow day={day} boat={boat} onOpen={() => setOpened(boat.id)} />
          </li>
        ))}
      </ul>
      {opened && <BoatDialog boatId={opened} onClose={() => setOpened(undefined)} />}
      <DutyList day={day} />
    </section>
  );
}

type BoatRowProps = { day: string; boat: BoatOut; onOpen: () => void };

function BoatRow({ day, boat, onOpen }: BoatRowProps) {
  const queryClient = useQueryClient();
  const join = useMutation({
    mutationFn: () => joinBoat(day, boat.id),
    onSettled: () => queryClient.invalidateQueries({ queryKey: boatsOn(day).queryKey }),
  });

  return (
    <article>
      <h3>{boat.name}</h3>
      <p>
        Leaves berth {boat.berth} at {clock.format(new Date(boat.leaves))}.{" "}
        {boat.seatsLeft === 0 ? "Full." : `${boat.seatsLeft} seats left.`}
      </p>
      <button type="button" onClick={onOpen}>
        About this boat
      </button>
      <button
        type="button"
        disabled={boat.seatsLeft === 0 || join.isPending || join.isSuccess}
        onClick={() => join.mutate()}
      >
        {join.isSuccess ? "You're on board" : "Join the crew"}
      </button>
      {join.isError && <p role="alert">That didn't work. The last seat may just have gone.</p>}
    </article>
  );
}

function DutyList({ day }: { day: string }) {
  const duties = useQuery(dutiesOn(day));

  if (duties.isPending) {
    return <Loading what="the duties" />;
  }
  if (duties.isError) {
    return <Problem what="the duties" />;
  }
  return (
    <section aria-labelledby="duties">
      <h2 id="duties">Helping ashore</h2>
      {duties.data.length === 0 && <p>Nothing to do ashore on this day.</p>}
      <ul>
        {duties.data.map((duty) => (
          <li key={duty.id}>
            {clock.format(new Date(duty.from))} to {clock.format(new Date(duty.until))}: {duty.task}
            , {duty.helper ?? <strong>nobody yet</strong>}
          </li>
        ))}
      </ul>
    </section>
  );
}

function BoatDialog({ boatId, onClose }: { boatId: string; onClose: () => void }) {
  const boat = useQuery(boatById(boatId));

  return (
    <dialog open aria-labelledby="boat-name">
      {boat.isPending && <Loading what="the boat" />}
      {boat.isError && <Problem what="the boat" />}
      {boat.data && (
        <>
          <h2 id="boat-name">{boat.data.name}</h2>
          <p>
            Built in {boat.data.built}, draught {(boat.data.draughtCm / 100).toFixed(2)} m
          </p>
          <SkipperCard skipperId={boat.data.skipperId} />
        </>
      )}
      <button type="button" onClick={onClose}>
        Close
      </button>
    </dialog>
  );
}

function SkipperCard({ skipperId }: { skipperId: string }) {
  const skipper = useQuery(skipperById(skipperId));

  if (skipper.isPending) {
    return <Loading what="the skipper" />;
  }
  if (skipper.isError) {
    return <Problem what="the skipper" />;
  }
  return (
    <p>
      Skipper: {skipper.data.name} ({skipper.data.certificate}), radio call {skipper.data.radioCall}
    </p>
  );
}
