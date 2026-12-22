// src/components/InviteButton.tsx
export function InviteButton({ email }: { email: string }) {
  const invite = useMutation({
    mutationFn: sendInvitation,
    onSuccess: () => toast.success("Invited."),
    onError: () => toast.error("The invitation was not saved."),
  });
  return <button onClick={() => invite.mutate(email)}>Invite</button>;
}

// src/server/invitations.ts
export async function saveInvitation(teamId: string, email: string) {
  await db.invitation.upsert({
    where: { teamId_email: { teamId, email } },
    create: { teamId, email },
    update: {},
  });
}
