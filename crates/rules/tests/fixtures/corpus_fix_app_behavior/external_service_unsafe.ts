// app/api/invite/route.ts
await fetch("https://api.resend.com/emails", {
  method: "POST",
  headers: { Authorization: `Bearer ${env.RESEND_API_KEY}`, "Content-Type": "application/json" },
  body: JSON.stringify(inviteMail),
});

// app/api/receipt/route.ts
const res = await fetch("https://api.resend.com/emails", {
  method: "POST",
  headers: { Authorization: `Bearer ${env.RESEND_API_KEY}`, "Content-Type": "application/json" },
  body: JSON.stringify(receiptMail),
});
if (!res.ok) throw new Error(`Receipt not sent: ${res.status}`);

// app/api/reset/route.ts
await fetch("https://api.resend.com/emails", {
  method: "POST",
  signal: AbortSignal.timeout(5000),
  headers: { Authorization: `Bearer ${env.RESEND_API_KEY}`, "Content-Type": "application/json" },
  body: JSON.stringify(resetMail),
});
