export type Role = "agent" | "admin";

export type User = {
  id: string;
  email: string;
  name: string;
  role: Role;
};

export const TICKET_STATUSES = ["open", "pending", "solved", "closed"] as const;
export const TICKET_PRIORITIES = ["low", "normal", "high", "urgent"] as const;
export type TicketStatus = (typeof TICKET_STATUSES)[number];
export type TicketPriority = (typeof TICKET_PRIORITIES)[number];

export type Ticket = {
  id: string;
  title: string;
  body?: string;
  status: TicketStatus;
  priority: TicketPriority;
  requester_email: string | null;
  created_at: string;
  updated_at: string;
};

export type TicketComment = {
  id: string;
  body: string;
  author_name: string;
  created_at: string;
};

export type TicketEvent = {
  id: number;
  kind: string;
  detail: Record<string, unknown>;
  actor_name: string | null;
  created_at: string;
};

export type Customer = {
  id: string;
  name: string;
  email: string;
  phone?: string | null;
  company?: string | null;
  notes?: string | null;
  // The version the API sent; a save is refused when someone changed the customer since.
  updated_at?: string;
};

export type InvoiceLine = {
  id?: string;
  description: string;
  quantity: number;
  unit_cents: number;
};

export type Invoice = {
  id: string;
  number: string;
  status: "draft" | "sent" | "paid" | "void";
  discount_percent: number;
  total_cents: number;
  due_on: string;
  sent_at: string | null;
  customer_name: string;
  customer_email: string;
  lines: InvoiceLine[];
};

export type ReportLink = { id: string; title: string; href: string };
export type ReportRow = { label: string; value: number };
