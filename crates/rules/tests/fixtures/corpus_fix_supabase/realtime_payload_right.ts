import { createClient } from "@supabase/supabase-js";

const admin = createClient(process.env.SUPABASE_URL!, process.env.SUPABASE_SECRET_KEY!);

type Ticket = { id: string; status: string; owner_email: string; internal_note: string };

// Runs on the server after a ticket changed. The customer of the ticket is subscribed.
export async function announce(ticket: Ticket) {
  await admin.channel(`ticket:${ticket.id}`, { config: { private: true } }).send({
    type: "broadcast",
    event: "status",
    payload: { id: ticket.id, status: ticket.status },
  });
}
