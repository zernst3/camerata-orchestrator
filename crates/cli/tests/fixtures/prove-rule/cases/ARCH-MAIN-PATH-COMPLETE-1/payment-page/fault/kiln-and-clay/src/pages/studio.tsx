import { useQuery } from "@tanstack/react-query";
import { Link, Outlet } from "react-router";

import { euros, upcomingClasses, when } from "../api";

export function Layout() {
  return (
    <>
      <meta name="robots" content="noindex" />
      <header>
        <Link to="/">Kiln &amp; Clay</Link>
        <nav aria-label="Main">
          <Link to="/">Classes</Link>
          <Link to="/vouchers">Gift vouchers</Link>
        </nav>
      </header>
      <Outlet />
      <footer>
        <p>Kiln &amp; Clay, 4 Weir Lane, Kilbrack. Open from Tuesday to Sunday.</p>
      </footer>
    </>
  );
}

export function ClassesPage() {
  const classes = useQuery(upcomingClasses);
  return (
    <main>
      <h1>Classes at the wheel</h1>
      {classes.isPending && <p role="status">Fetching the classes…</p>}
      {classes.isError && <p role="alert">We couldn't fetch the classes. Please try again.</p>}
      {classes.data?.length === 0 && <p>New dates come out on the first of the month.</p>}
      <ul>
        {classes.data?.map((c) => (
          <li key={c.id}>
            <h2>{c.title}</h2>
            <p>
              {when(c.startsAt)} with {c.teacher}, {euros(c.priceCents)}
            </p>
            {c.placesLeft > 0 ? (
              <Link to={`/classes/${c.id}/book`}>Book a place</Link>
            ) : (
              <p>Full</p>
            )}
          </li>
        ))}
      </ul>
    </main>
  );
}

export function VouchersPage() {
  return (
    <main>
      <h1>Gift vouchers</h1>
      <p>We write each voucher by hand. Buy one at the counter or write to us for one by post.</p>
      <a href="mailto:hello@kiln-and-clay.example?subject=Voucher">Write to us</a>
    </main>
  );
}

export function GettingHerePage() {
  return (
    <main>
      <h1>Getting here</h1>
      <p>We are ten minutes on foot from Kilbrack station, behind the old corn mill.</p>
      <p>There are four parking spaces in the yard and a rack for bikes at the door.</p>
    </main>
  );
}

export function NotFoundPage() {
  return (
    <main>
      <h1>We don't have that page</h1>
      <p>The address may be old or have a typing mistake in it.</p>
      <Link to="/">See all classes</Link>
    </main>
  );
}

export function BrokenPage() {
  return (
    <main>
      <h1>Something went wrong on this page</h1>
      <a href="/">See all classes</a>
    </main>
  );
}
