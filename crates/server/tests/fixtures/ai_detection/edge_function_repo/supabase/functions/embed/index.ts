// Made-up edge function for AI detection tests: model SDK imported by URL.
import { Anthropic } from "https://esm.sh/@anthropic-ai/sdk@0.30.0";

Deno.serve(async () => new Response(String(typeof Anthropic)));
