import { signedIn } from "@/lib/session";

export default async function Page() {
  const { supabase } = await signedIn();
  const { data } = await supabase.from("processed_events").select("id, received_at").order("received_at").limit(50);
  return <p>{data?.length ?? 0} events</p>;
}
