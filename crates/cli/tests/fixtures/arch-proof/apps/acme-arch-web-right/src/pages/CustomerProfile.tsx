import { useEffect, useState, type FormEvent } from "react";
import { useParams } from "react-router-dom";
import { getCustomer, storeCustomerProfile } from "../api/customers";
import type { Customer } from "../types";

export function CustomerProfile() {
  const { id = "" } = useParams();
  const [customer, setCustomer] = useState<Customer | null>(null);
  const [saved, setSaved] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    getCustomer(id).then(setCustomer).catch((e: Error) => setError(e.message));
  }, [id]);

  async function save(event: FormEvent) {
    event.preventDefault();
    if (!customer) return;
    try {
      const { id: _id, ...profile } = customer;
      setCustomer(await storeCustomerProfile(id, profile));
      setSaved(true);
    } catch (e) {
      setError((e as Error).message);
    }
  }

  if (error) return <p className="error">{error}</p>;
  if (!customer) return <p>Loading</p>;
  const field = (key: "name" | "email" | "phone" | "company") => (
    <label>
      {key}
      <input
        value={customer[key] ?? ""}
        onChange={(e) => {
          setSaved(false);
          setCustomer({ ...customer, [key]: e.target.value });
        }}
      />
    </label>
  );
  return (
    <form onSubmit={save}>
      <h1>{customer.name}</h1>
      {field("name")}
      {field("email")}
      {field("phone")}
      {field("company")}
      <button type="submit">Save</button>
      {saved && <p>Saved</p>}
    </form>
  );
}
