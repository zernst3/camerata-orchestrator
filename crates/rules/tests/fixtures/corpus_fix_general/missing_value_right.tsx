// app/invite/[code]/page.tsx
export default async function Invite({ params }) {
  const { code } = await params;
  const { data: invite, error } = await admin
    .from("invites")
    .select("email, teams(name)")
    .eq("code", code)
    .maybeSingle();
  if (error) throw error;
  if (!invite) return notFound();
  return <h1>Join {invite.teams.name}</h1>;
}
