"use client";
// The Acme reply draft button: a made-up client component (acme-ai-sample, #786) that imports the
// shared reply drafter.
import { draftReply } from "../lib/replyDraft";

export const onDraft = (text: string) => draftReply(text);
