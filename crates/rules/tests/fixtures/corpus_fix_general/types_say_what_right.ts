// lib/profile.ts
export async function loadProfile(userId: string) {
  return db.query("select name from profiles where id = $1", [userId]);
}

// supabase/migrations/001.sql
export const schema = "create table profiles (id uuid primary key references auth.users (id), name text)";

// app/account/page.tsx
const user = await requireUser();
const profile = await loadProfile(user.id);
