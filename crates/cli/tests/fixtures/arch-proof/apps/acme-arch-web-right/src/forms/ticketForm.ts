import type { NewTicket } from "../api/tickets";
import type { TicketPriority } from "../types";

export type TicketFormValues = {
  title: string;
  body: string;
  priority: TicketPriority;
  customerId: string;
  requesterEmail: string;
};

// The server holds the same limit on a title.
export const TITLE_MAX = 120;

export const emptyTicketForm: TicketFormValues = {
  title: "",
  body: "",
  priority: "normal",
  customerId: "",
  requesterEmail: "",
};

export function ticketFormErrors(values: TicketFormValues) {
  const errors: Partial<Record<keyof TicketFormValues, string>> = {};
  if (!values.title.trim()) errors.title = "Give the ticket a title.";
  if (values.title.length > TITLE_MAX) errors.title = `Keep the title under ${TITLE_MAX} characters.`;
  if (!values.body.trim()) errors.body = "Describe the problem.";
  return errors;
}

export function toTicketBody(values: TicketFormValues): NewTicket {
  const ticket: NewTicket = {
    title: values.title.trim(),
    body: values.body.trim(),
    priority: values.priority,
  };
  if (values.customerId) ticket.customerId = values.customerId;
  if (values.requesterEmail.trim()) ticket.requesterEmail = values.requesterEmail.trim();
  return ticket;
}
