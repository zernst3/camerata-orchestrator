import { apiFetch } from "./client";
import type { Ticket, TicketComment, TicketEvent, TicketPriority, TicketStatus } from "../types";

export type NewTicket = {
  title: string;
  body: string;
  priority?: TicketPriority;
  customerId?: string;
  requesterEmail?: string;
};

export async function listTickets(status?: TicketStatus, signal?: AbortSignal) {
  const query = status ? `?status=${status}` : "";
  const data = await apiFetch<{ tickets: Ticket[] }>(`/api/tickets${query}`, { signal });
  return data.tickets;
}

export async function ticketStats() {
  const data = await apiFetch<{ counts: Record<TicketStatus, number> }>("/api/tickets/stats");
  return data.counts;
}

export async function getTicket(id: string) {
  return apiFetch<{ ticket: Ticket; comments: TicketComment[] }>(`/api/tickets/${id}`);
}

export async function addComment(id: string, text: string) {
  const data = await apiFetch<{ comment: TicketComment }>(`/api/tickets/${id}/comments`, {
    method: "POST",
    body: { body: text, via: "web" },
  });
  return data.comment;
}

export async function ticketHistory(id: string) {
  const data = await apiFetch<{ events: TicketEvent[] }>(`/api/tickets/${id}/history`);
  return data.events;
}

export async function createTicket(ticket: NewTicket) {
  const data = await apiFetch<{ ticket: Ticket }>("/api/tickets", { method: "POST", body: ticket });
  return data.ticket;
}

export async function updateTicket(
  id: string,
  changes: Partial<Pick<Ticket, "title" | "status" | "priority">>,
) {
  const data = await apiFetch<{ ticket: Ticket }>(`/api/tickets/${id}`, {
    method: "PATCH",
    body: changes,
  });
  return data.ticket;
}

export async function setTicketStatus(id: string, status: TicketStatus) {
  return updateTicket(id, { status });
}

export async function setTicketPriority(id: string, priority: TicketPriority) {
  return updateTicket(id, { priority });
}

export async function renameTicket(id: string, title: string) {
  return updateTicket(id, { title });
}

export async function reopenTicket(id: string) {
  return setTicketStatus(id, "open");
}

export async function watchTicket(id: string) {
  await apiFetch<void>(`/api/tickets/${id}/watchers`, { method: "POST" });
}

export async function unwatchTicket(id: string) {
  await apiFetch<void>(`/api/tickets/${id}/watchers`, { method: "DELETE" });
}

export async function solveTicket(id: string) {
  return setTicketStatus(id, "solved");
}

export async function closeTicket(id: string) {
  const data = await apiFetch<{ ticket: Ticket }>(`/api/tickets/${id}/close`, { method: "POST" });
  return data.ticket;
}
