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

function CustomerView({ id }: { id: string }) {
  const [customer, setCustomer] = useState<Customer | null>(null);
  const [saved, setSaved] = useState(false);
  const [saving, setSaving] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [saveError, setSaveError] = useState<string | null>(null);

  useEffect(() => {
    let current = true;
    getCustomer(id)
      .then((found) => current && setCustomer(found))
      .catch((e: Error) => current && setLoadError(e.message));
    return () => {
      current = false;
    };
  }, [id]);

  async function save(event: FormEvent) {
    event.preventDefault();
    if (!customer || saving) return;
    setSaving(true);
    setSaveError(null);
    try {
      const { id: _id, ...profile } = customer;
      setCustomer(await storeCustomerProfile(id, profile));
      setSaved(true);
    } catch (e) {
      // The edits stay in the form, so they can be saved again.
      setSaveError((e as Error).message);
    } finally {
      setSaving(false);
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
      <button type="submit" disabled={saving}>
        Save
      </button>
      {saved && <p>Saved</p>}
      {saveError && <p className="error">{saveError}</p>}
    </form>
  );
}
