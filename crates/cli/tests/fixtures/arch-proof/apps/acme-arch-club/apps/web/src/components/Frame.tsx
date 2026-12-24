import { NavLink, Outlet, useNavigate } from "react-router-dom";
import { api } from "../api/client";
import { MeProvider, useMe } from "../lib/me";
import { ACCOUNT_MENU, COACH_MENU, MAIN_MENU, OFFICE_MENU, type MenuEntry } from "../lib/menu";
import { useAction } from "../lib/useAction";
import { Envelope } from "./Envelope";

function Links({ entries }: { entries: MenuEntry[] }) {
  return entries.map((entry) => (
    <NavLink key={entry.to} to={entry.to} end>
      {entry.label}
    </NavLink>
  ));
}

function Top() {
  const { me } = useMe();
  const navigate = useNavigate();
  const leave = useAction(async () => {
    await api.post("/auth/logout");
    navigate("/login");
  });
  return (
    <header className="top">
      <NavLink to="/">Acme Club</NavLink>
      <nav aria-label="Main">
        <Links entries={MAIN_MENU} />
        {me.role === "office" && <Links entries={OFFICE_MENU} />}
        {me.role === "coach" && <Links entries={COACH_MENU} />}
      </nav>
      <Envelope start={me.unread} />
      <NavLink to="/account">{me.name}</NavLink>
      <button type="button" className="plain" onClick={leave.run} disabled={leave.running}>
        Sign out
      </button>
    </header>
  );
}

/** The frame of every page behind the login. */
export function Frame() {
  return (
    <MeProvider>
      <Top />
      <main>
        <Outlet />
      </main>
    </MeProvider>
  );
}

/** The pages under "My account" have their own menu. */
export function AccountFrame() {
  return (
    <>
      <nav aria-label="My account" className="top">
        <Links entries={ACCOUNT_MENU} />
      </nav>
      <Outlet />
    </>
  );
}

/** Pages that only people with one of these roles see. The server checks the same on each call. */
export function OnlyFor({ roles }: { roles: string[] }) {
  const { me } = useMe();
  return roles.includes(me.role) ? <Outlet /> : <p>This page is for the people who work here.</p>;
}
