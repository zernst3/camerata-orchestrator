import { useState } from "react";
import { NavLink } from "react-router-dom";
import { useSession } from "../session";

export function Nav() {
  const { user, signOut } = useSession();
  const [signOutFailed, setSignOutFailed] = useState(false);
  if (!user) return null;
  return (
    <nav>
      <strong>Acme Desk</strong>
      <NavLink to="/">Dashboard</NavLink>
      <NavLink to="/tickets">Tickets</NavLink>
      <NavLink to="/customers">Customers</NavLink>
      <NavLink to="/reports">Reports</NavLink>
      {user.role === "admin" && <NavLink to="/admin">Team</NavLink>}
      <button
        type="button"
        onClick={() => {
          setSignOutFailed(false);
          signOut().catch(() => setSignOutFailed(true));
        }}
      >
        Sign out
      </button>
      {signOutFailed && <span className="error">Could not sign out. Try again.</span>}
    </nav>
  );
}
