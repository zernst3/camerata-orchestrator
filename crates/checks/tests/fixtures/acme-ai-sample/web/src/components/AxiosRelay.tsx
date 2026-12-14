"use client";
// The Acme relay box: a made-up client component (acme-ai-sample, #754). It posts to the app's
// own endpoint with the visitor's session; the provider URL rides in the body for the server.
import axios from "axios";

export const relay = (question: string, sessionToken: string) =>
  axios.post("/api/chat", { upstream: "https://api.mistral.ai/v1/chat/completions", question }, { // planted: browser-provider-axios-body-url-twin
    headers: { Authorization: `Bearer ${sessionToken}` },
  });
