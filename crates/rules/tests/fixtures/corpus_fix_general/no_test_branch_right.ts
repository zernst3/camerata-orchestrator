// lib/mail.ts
export function createMailer(): Mailer {
  if (process.env.NODE_ENV === "development") {
    return { send: async (mail) => console.log("mail to", mail.to, mail.subject) };
  }
  return new ResendMailer(process.env.RESEND_API_KEY!);
}

// server.ts
export const app = buildApp({ mailer: createMailer(), now: () => new Date() });
if (process.env.NODE_ENV !== "test") app.listen(3000);
