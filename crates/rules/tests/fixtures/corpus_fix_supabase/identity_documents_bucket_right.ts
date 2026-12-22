// scripts/create-buckets.ts
import { createClient } from "@supabase/supabase-js";

const admin = createClient(process.env.SUPABASE_URL!, process.env.SUPABASE_SECRET_KEY!);

const { error } = await admin.storage.createBucket("verification", {
  public: false,
  fileSizeLimit: "10MB",
  allowedMimeTypes: ["image/jpeg", "image/png", "application/pdf"],
});
if (error) throw error;

// app/verification/actions.ts
"use server";

import { redirect } from "next/navigation";
import { createClient } from "@/lib/supabase/server";

export async function submitPassport(form: FormData) {
  const supabase = await createClient();
  const { data } = await supabase.auth.getUser();
  if (!data.user) redirect("/sign-in");

  const passport = form.get("passport");
  if (!(passport instanceof File)) redirect("/verification");

  const { error } = await supabase.storage
    .from("verification")
    .upload(`${data.user.id}/${crypto.randomUUID()}`, passport);
  if (error) throw new Error("The passport could not be saved.");
  redirect("/verification/received");
}
