import { useState, type FormEvent } from "react";
import { Link } from "react-router-dom";
import { apiFetch } from "../api/client";
import { useSession } from "../session";
import type { User } from "../types";

export function Signup() {
  const { setUser } = useSession();
  const [email, setEmail] = useState("");
  const [name, setName] = useState("");
  const [password, setPassword] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (saving) return;
    if (password.length < 10) {
      setError("Use at least 10 characters for the password.");
      return;
    }
    setSaving(true);
    setError(null);
    try {
      const data = await apiFetch<{ user: User }>("/api/users", {
        method: "POST",
        body: { email, name, password },
      });
      setUser(data.user);
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setSaving(false);
    }
  }

  return (
    <form onSubmit={submit}>
      <h1>Create your Acme Desk account</h1>
      <label>
        Your name
        <input value={name} onChange={(e) => setName(e.target.value)} required />
      </label>
      <label>
        Work email
        <input type="email" value={email} onChange={(e) => setEmail(e.target.value)} required />
      </label>
      <label>
        Password
        <input
          type="password"
          value={password}
          onChange={(e) => setPassword(e.target.value)}
          minLength={10}
          required
        />
      </label>
      {error && <p className="error">{error}</p>}
      <button type="submit" disabled={saving}>
        Create account
      </button>
      <p>
        Have an account? <Link to="/">Sign in</Link>
      </p>
    </form>
  );
}
