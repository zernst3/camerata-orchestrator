export const mailer = {
  send: (mail: { to: string; link: string }) =>
    fetch(process.env.MAIL_URL!, { method: "POST", body: JSON.stringify(mail) }),
};
