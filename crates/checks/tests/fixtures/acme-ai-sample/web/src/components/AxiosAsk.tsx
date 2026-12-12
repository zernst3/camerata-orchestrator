"use client";
// The Acme axios ask box: a made-up client component (acme-ai-sample, #754). It calls the model
// API straight from the browser through axios, with the key in a header of a bound request.
import axios from "axios";

const acmeKey = "acme-demo-key";

const request = {
  method: "post",
  url: "https://api.mistral.ai/v1/chat/completions", // planted: browser-provider-axios
  headers: { Authorization: `Bearer ${acmeKey}` },
};

export const askAxios = () => axios(request);
