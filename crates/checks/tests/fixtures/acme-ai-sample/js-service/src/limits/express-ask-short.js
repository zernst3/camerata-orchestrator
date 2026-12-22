// The bounded Acme question route: a made-up Express app (acme-ai-sample, #382). It loads its libraries with
// `require`, as plain Node code does.
const express = require("express");
const OpenAI = require("openai");

const app = express();
const client = new OpenAI();

app.post("/ask-short", async (req, res) => {
  const reply = await client.chat.completions.create({ model: "acme-chat-small-3", messages: req.body.messages, max_completion_tokens: 900 }); // planted: limits-express-no-cap-twin
  res.json(reply.choices[0].message);
});

module.exports = { app };
