import { inngest } from "../client";
import { mailer } from "../mailer";

export const sendMail = inngest.createFunction(
  { id: "send-mail" },
  { event: "mail/requested" },
  async ({ event }) => {
    console.log("mail requested", event.data);
    await mailer.send(event.data);
  },
);
