import { useState, type FormEvent } from "react";
import { useNavigate } from "react-router-dom";
import { createTicket } from "../api/tickets";
import {
  emptyTicketForm,
  ticketFormErrors,
  TITLE_MAX,
  toTicketBody,
  type TicketFormValues,
} from "../forms/ticketForm";
import { TICKET_PRIORITIES, type TicketPriority } from "../types";

export function NewTicketPage() {
  const navigate = useNavigate();
  const [values, setValues] = useState<TicketFormValues>(emptyTicketForm);
  const [errors, setErrors] = useState<ReturnType<typeof ticketFormErrors>>({});
  const [failure, setFailure] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  function set<K extends keyof TicketFormValues>(key: K, value: TicketFormValues[K]) {
    setValues((current) => ({ ...current, [key]: value }));
  }

  async function submit(event: FormEvent) {
    event.preventDefault();
    const found = ticketFormErrors(values);
    setErrors(found);
    if (Object.keys(found).length > 0 || saving) return;
    setSaving(true);
    setFailure(null);
    try {
      const ticket = await createTicket(toTicketBody(values));
      navigate(`/tickets/${ticket.id}`);
    } catch (e) {
      setFailure((e as Error).message);
    } finally {
      setSaving(false);
    }
  }

  return (
    <form onSubmit={submit}>
      <h1>New ticket</h1>
      <label>
        Title
        <input value={values.title} maxLength={TITLE_MAX} onChange={(e) => set("title", e.target.value)} />
      </label>
      {errors.title && <p className="error">{errors.title}</p>}
      <label>
        What happened
        <textarea value={values.body} onChange={(e) => set("body", e.target.value)} />
      </label>
      {errors.body && <p className="error">{errors.body}</p>}
      <label>
        Priority
        <select value={values.priority} onChange={(e) => set("priority", e.target.value as TicketPriority)}>
          {TICKET_PRIORITIES.map((priority) => (
            <option key={priority} value={priority}>
              {priority}
            </option>
          ))}
        </select>
      </label>
      <label>
        Requester email
        <input
          type="email"
          value={values.requesterEmail}
          onChange={(e) => set("requesterEmail", e.target.value)}
        />
      </label>
      {failure && <p className="error">{failure}</p>}
      <button type="submit" disabled={saving}>
        {saving ? "Creating" : "Create ticket"}
      </button>
    </form>
  );
}
