"use client";
// The Acme demo chat: a made-up client component (acme-ai-sample, #371). The key comes from a
// public-prefixed variable, which the public environment variable rule reports; the switch is
// still this rule's finding, once, and it points to that rule for the key.
import OpenAI from "openai";

const demoKey = process.env.NEXT_PUBLIC_ACME_OPENAI_KEY;
export const demoClient = new OpenAI({ apiKey: demoKey, dangerouslyAllowBrowser: true }); // planted: browser-public-key-switch
