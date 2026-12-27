import type { Email } from "@/lib/email";

export function welcomeEmail(to: string, name: string): Email {
  return {
    to,
    subject: "Welcome to Acme Shop",
    html: `<p>Hi ${escapeHtml(name)},</p><p>Thanks for joining Acme Shop. Happy shopping!</p>`,
  };
}

export function shippingEmail(to: string, orderId: string, trackingNumber: string): Email {
  return {
    to,
    subject: "Your order is on its way",
    html: `<p>Order ${orderId.slice(0, 8)} has shipped. Tracking number: ${escapeHtml(trackingNumber)}.</p>`,
  };
}

export function sharedProductEmail(to: string, productName: string): Email {
  return {
    to,
    subject: "A friend found something at Acme Shop",
    html: `<p>Have a look at ${escapeHtml(productName)} in our shop.</p>`,
  };
}

export function questionEmail(to: string, from: string, question: string): Email {
  return { to, replyTo: from, subject: "Question from the shop", html: `<p>${escapeHtml(question)}</p>` };
}

export function cartReminderEmail(to: string, name: string | null): Email {
  return {
    to,
    subject: "You left something in your cart",
    html: `<p>Hi ${escapeHtml(name ?? "there")},</p><p>Your cart is waiting for you.</p>`,
  };
}

function escapeHtml(value: string): string {
  return value
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}
