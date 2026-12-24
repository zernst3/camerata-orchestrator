// lib/invite.ts
export async function sendInvite(email: string, token: string) {
  const base = process.env.APP_URL || "http://localhost:3000";
  const resend = new Resend(process.env.RESEND_API_KEY);
  const { error } = await resend.emails.send({
    from: "team@example.com",
    to: email,
    subject: "Your invitation",
    html: `<a href="${base}/join/${token}">Join</a>`,
  });
  if (error) throw error;
}
