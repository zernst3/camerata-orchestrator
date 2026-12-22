import { NavLink } from "react-router-dom";
import { useSession } from "../session";

export function Nav() {
  const { user, signOut } = useSession();
  if (!user) return null;
  return (
    <nav>
      <strong>Acme Desk</strong>
      <NavLink to="/">Dashboard</NavLink>
      <NavLink to="/tickets">Tickets</NavLink>
      <NavLink to="/customers">Customers</NavLink>
      <NavLink to="/reports">Reports</NavLink>
      {user.role === "admin" && <NavLink to="/admin">Team</NavLink>}
      <button type="button" onClick={() => void signOut()}>
        Sign out
      </button>
    </nav>
  );
}
