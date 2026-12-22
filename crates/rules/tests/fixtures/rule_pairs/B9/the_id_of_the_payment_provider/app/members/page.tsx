import { signedIn } from "@/lib/session";

export default async function Page() {
  const { supabase } = await signedIn();
  const { data } = await supabase.from("members").select("id, name, stripe_customer_id").order("id").limit(50);
  if (!data) return <p>The list could not be loaded.</p>;
  return (
    <ul>
      {data.map((row) => (
        <li key={row.id} data-customer={row.stripe_customer_id}>{row.name}</li>
      ))}
    </ul>
  );
}
