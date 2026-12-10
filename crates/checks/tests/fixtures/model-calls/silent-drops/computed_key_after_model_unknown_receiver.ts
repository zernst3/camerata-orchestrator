export function send(api, k, v) {
  return api.chat.completions.create({ model: "acme-a", [k]: v, messages: [] });
}
