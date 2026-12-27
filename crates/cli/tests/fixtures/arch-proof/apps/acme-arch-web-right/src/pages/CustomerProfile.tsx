import { useEffect, useState, type FormEvent } from "react";
import { useParams } from "react-router-dom";
import { getCustomer, storeCustomerProfile } from "../api/customers";
import type { Customer } from "../types";

// Keyed by the customer's id: moving to another customer starts a new page, so a save or an
// answer for the customer before never lands on it.
export function CustomerProfile() {
  const { id = "" } = useParams();
  return <CustomerView key={id} id={id} />;
}

type Save = { status: "editing" | "saving" | "saved" } | { status: "failed"; message: string };

function CustomerView({ id }: { id: string }) {
  const [customer, setCustomer] = useState<Customer | null>(null);
  const [save, setSave] = useState<Save>({ status: "editing" });
  const saving = save.status === "saving";
  const [loadError, setLoadError] = useState<string | null>(null);

  useEffect(() => {
    let current = true;
    getCustomer(id)
      .then((found) => current && setCustomer(found))
      .catch((e: Error) => current && setLoadError(e.message));
    return () => {
      current = false;
    };
  }, [id]);

  async function store(event: FormEvent) {
    event.preventDefault();
    if (!customer || saving) return;
    setSave({ status: "saving" });
    try {
      const { id: _id, ...profile } = customer;
      setCustomer(await storeCustomerProfile(id, profile));
      setSave({ status: "saved" });
    } catch (e) {
      // The edits stay in the form, so they can be saved again.
      setSave({ status: "failed", message: (e as Error).message });
    }
  }

  if (loadError) return <p className="error">{loadError}</p>;
  if (!customer) return <p>Loading</p>;
  const field = (key: "name" | "email" | "phone" | "company") => (
    <label>
      {key}
      <input
        value={customer[key] ?? ""}
        readOnly={saving}
        onChange={(e) => {
          setSave({ status: "editing" });
          setCustomer({ ...customer, [key]: e.target.value });
        }}
      />
    </label>
  );
  return (
    <form onSubmit={store}>
      <h1>{customer.name}</h1>
      {field("name")}
      {field("email")}
      {field("phone")}
      {field("company")}
      <button type="submit" disabled={saving}>
        Save
      </button>
      {save.status === "saved" && <p>Saved</p>}
      {save.status === "failed" && <p className="error">{save.message}</p>}
    </form>
  );
}
