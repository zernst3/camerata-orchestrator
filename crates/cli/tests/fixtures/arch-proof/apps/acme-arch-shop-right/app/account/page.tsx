import Link from "next/link";
import { redirect } from "next/navigation";
import { createClient } from "@/lib/supabase/server";
import { NameForm } from "./NameForm";

export default async function AccountPage() {
  const supabase = await createClient();
  const {
    data: { user },
  } = await supabase.auth.getUser();
  if (!user) {
    redirect("/login?next=/account");
  }

  const { data: profile } = await supabase
    .from("profiles")
    .select("email, display_name")
    .eq("id", user.id)
    .single();

  return (
    <section>
      <h1>Hello, {profile?.display_name ?? "there"}</h1>
      <p>Signed in as {profile?.email}</p>
      <NameForm name={profile?.display_name ?? ""} />
      <Link href="/account/orders">Your orders</Link>
    </section>
  );
}
