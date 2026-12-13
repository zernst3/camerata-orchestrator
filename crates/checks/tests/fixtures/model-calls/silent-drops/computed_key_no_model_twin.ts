export function notify(sms, field, value) {
  return sms.messages.create({ [field]: value, body: "hi" });
}
