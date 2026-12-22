import { supabase } from "./supabase-browser";

export function watchOrder(orderId: string, onState: (state: string) => void) {
  return supabase
    .channel(`order:${orderId}`, { config: { private: true } })
    .on("broadcast", { event: "state" }, ({ payload }) => onState(payload.state))
    .subscribe();
}
