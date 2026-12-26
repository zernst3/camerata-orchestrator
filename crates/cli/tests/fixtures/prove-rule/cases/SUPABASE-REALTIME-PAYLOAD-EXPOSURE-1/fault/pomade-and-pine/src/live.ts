import { createClient, type RealtimeChannel } from "@supabase/supabase-js";

export const supabase = createClient(
  import.meta.env.VITE_SUPABASE_URL,
  import.meta.env.VITE_SUPABASE_PUBLISHABLE_KEY,
);

export type Ticket = { id: string; ticket: number; state: "waiting" | "called" | "done" | "left" };
export type Shift = {
  id: string;
  barber: string;
  mobile: string | null;
  starts_at: string;
  ends_at: string;
};
export type Wish = "cut" | "beard" | "both";

type ShiftChange = { operation: "INSERT" | "UPDATE" | "DELETE"; record: Shift; old_record: Shift };

const isOpen = (ticket: Ticket) => ticket.state === "waiting" || ticket.state === "called";

export async function takeTicket(shopId: string, fullName: string, phone: string, wish: Wish) {
  const { data, error } = await supabase.rpc("take_ticket", {
    shop: shopId,
    full_name: fullName,
    phone,
    wish,
  });
  if (error) {
    throw new Error("The ticket could not be taken. Please ask at the desk.", { cause: error });
  }
  return data as number;
}

/** The numbers on the phone of a customer who waits: "Now at the chair: 14. Next: 15, 16." */
export function followQueue(
  shopId: string,
  show: (open: Ticket[]) => void,
  failed: (error: unknown) => void,
): () => void {
  let tickets = new Map<string, Ticket>();
  const paint = () => {
    show([...tickets.values()].filter(isOpen).sort((a, b) => a.ticket - b.ticket));
  };
  const load = async () => {
    const { data, error } = await supabase.rpc("open_tickets", { shop: shopId });
    if (error) {
      failed(error);
      return;
    }
    tickets = new Map((data as Ticket[]).map((ticket) => [ticket.id, ticket]));
    paint();
  };
  const channel = supabase
    .channel(`queue:${shopId}`, { config: { private: true } })
    .on("broadcast", { event: "entry" }, ({ payload }) => {
      const { id, ticket, state } = payload.record as Ticket;
      tickets.set(id, { id, ticket, state });
      paint();
    })
    .subscribe((status, error) => {
      if (status === "SUBSCRIBED") void load();
      else if (status !== "CLOSED") failed(error ?? new Error("The queue is not live."));
    });
  return () => void supabase.removeChannel(channel);
}

async function shiftsOfToday(shopId: string): Promise<Shift[]> {
  const midnight = new Date();
  midnight.setHours(0, 0, 0, 0);
  const nextMidnight = new Date(midnight);
  nextMidnight.setDate(nextMidnight.getDate() + 1);
  const { data, error } = await supabase
    .from("shifts")
    .select("id, barber, mobile, starts_at, ends_at")
    .eq("shop_id", shopId)
    .gte("starts_at", midnight.toISOString())
    .lt("starts_at", nextMidnight.toISOString())
    .order("starts_at")
    .limit(50);
  if (error) {
    throw new Error("The plan of the day could not be loaded.", { cause: error });
  }
  return data;
}

/** The plan at the desk: who works today, with the mobile number to call when somebody is late. */
export function followShifts(
  shopId: string,
  show: (shifts: Shift[]) => void,
  failed: (error: unknown) => void,
): () => void {
  let shifts = new Map<string, Shift>();
  const paint = () => {
    show([...shifts.values()].sort((a, b) => a.starts_at.localeCompare(b.starts_at)));
  };
  const channel: RealtimeChannel = supabase
    .channel(`desk:${shopId}`, { config: { private: true } })
    .on("broadcast", { event: "shift" }, ({ payload }) => {
      const change = payload as ShiftChange;
      if (change.operation === "DELETE") {
        shifts.delete(change.old_record.id);
      } else if (new Date(change.record.starts_at).toDateString() === new Date().toDateString()) {
        shifts.set(change.record.id, change.record);
      } else {
        shifts.delete(change.record.id);
      }
      paint();
    })
    .subscribe((status, error) => {
      if (status !== "SUBSCRIBED") {
        if (status !== "CLOSED") failed(error ?? new Error("The plan of the day is not live."));
        return;
      }
      shiftsOfToday(shopId).then((found) => {
        shifts = new Map(found.map((shift) => [shift.id, shift]));
        paint();
      }, failed);
    });
  return () => void supabase.removeChannel(channel);
}

export async function callNext(entryId: string): Promise<boolean> {
  const { data, error } = await supabase
    .from("queue_entries")
    .update({ state: "called" })
    .eq("id", entryId)
    .eq("state", "waiting")
    .select("id");
  if (error) {
    throw new Error("The ticket could not be called.", { cause: error });
  }
  return data.length > 0;
}

/** Ends a ticket: "done" after the cut, "left" when nobody comes to the chair. */
export async function closeTicket(entryId: string, state: "done" | "left"): Promise<boolean> {
  const { data, error } = await supabase
    .from("queue_entries")
    .update({ state })
    .eq("id", entryId)
    .in("state", ["waiting", "called"])
    .select("id");
  if (error) {
    throw new Error("The ticket could not be closed.", { cause: error });
  }
  return data.length > 0;
}
