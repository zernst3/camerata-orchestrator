import { useEffect, useState } from "react";
import { apiFetch } from "../api/client";
import type { Role, User } from "../types";

export function Admin() {
  const [users, setUsers] = useState<User[]>([]);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    apiFetch<{ users: User[] }>("/api/admin/users")
      .then((data) => setUsers(data.users))
      .catch((e: Error) => setError(e.message));
  }, []);

  async function changeRole(user: User, role: Role) {
    setError(null);
    try {
      const data = await apiFetch<{ user: User }>(`/api/admin/users/${user.id}/role`, {
        method: "PATCH",
        body: { role },
      });
      setUsers((list) => list.map((u) => (u.id === user.id ? data.user : u)));
    } catch (e) {
      setError((e as Error).message);
    }
  }

  return (
    <section>
      <h1>Team</h1>
      {error && <p className="error">{error}</p>}
      <table>
        <tbody>
          {users.map((user) => (
            <tr key={user.id}>
              <td>{user.name}</td>
              <td>{user.email}</td>
              <td>
                <select value={user.role} onChange={(e) => void changeRole(user, e.target.value as Role)}>
                  <option value="agent">agent</option>
                  <option value="admin">admin</option>
                </select>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </section>
  );
}
