//! The fix of `ARCH-WEBHOOK-EVENT-DEDUP-1` in an app that has only the Supabase client (#1634):
//! one transaction means a database function there. The code after the fix is silent with every
//! check of the code on, and each part of the fix that is left out is reported.
//!
//! The handler Stripe's page asks for is silent too: it stores the whole event, answers at once
//! and leaves the effect to the app's own worker. A model judges whether an early answer loses an
//! event, by the text that `crates/rules/tests/cascade_and_webhook_rule_texts.rs` pins.

use camerata_checks::arch_checker::{all_checkers, ArchViolation, RepoView};

const TABLES: &str = "\
create table public.wallets (
  user_id uuid primary key references auth.users (id) on delete restrict,
  balance_cents bigint not null check (balance_cents >= 0)
);
alter table public.wallets enable row level security;
create policy \"read own wallet\" on public.wallets for select to authenticated
  using ((select auth.uid()) = user_id);
create table public.payment_events (
  event_id text primary key,
  received_at timestamptz not null default now()
);
alter table public.payment_events enable row level security;
create policy \"nobody\" on public.payment_events for all to authenticated
  using (false) with check (false);
";

const FUNCTION: &str = "\
create function public.apply_payment(p_event_id text, p_user_id uuid, p_cents bigint)
returns void language plpgsql security definer set search_path = '' as $$
begin
  insert into public.payment_events (event_id) values (p_event_id)
    on conflict (event_id) do nothing;
  if not found then
    return;
  end if;
  update public.wallets set balance_cents = balance_cents + p_cents where user_id = p_user_id;
end;
$$;
";

const RIGHTS: &str = "\
revoke execute on function public.apply_payment(text, uuid, bigint)
  from public, anon, authenticated;
grant execute on function public.apply_payment(text, uuid, bigint) to service_role;
";

const HANDLER: &str = r#"import Stripe from "stripe";
import { createClient } from "@supabase/supabase-js";

const stripe = new Stripe(process.env.STRIPE_SECRET_KEY!);

export async function POST(request: Request) {
  const body = await request.text();
  const signature = request.headers.get("stripe-signature");
  if (!signature) return new Response("missing signature", { status: 400 });
  let event: Stripe.Event;
  try {
    event = stripe.webhooks.constructEvent(body, signature, process.env.STRIPE_WEBHOOK_SECRET!);
  } catch {
    return new Response("bad signature", { status: 400 });
  }
  if (event.type !== "checkout.session.completed") return new Response(null, { status: 200 });
  const session = event.data.object;
  const supabase = createClient(process.env.SUPABASE_URL!, process.env.SUPABASE_SECRET_KEY!);
  const { error } = await supabase.rpc("apply_payment", {
    p_event_id: event.id,
    p_user_id: session.client_reference_id,
    p_cents: session.amount_total,
  });
  return new Response(null, { status: error ? 500 : 200 });
}
"#;

const QUEUE_TABLE: &str = "\
create table public.payment_queue (
  event_id text primary key,
  payload jsonb not null,
  status text not null default 'pending' check (status in ('pending', 'done')),
  received_at timestamptz not null default now()
);
alter table public.payment_queue enable row level security;
create policy \"nobody\" on public.payment_queue for all to authenticated
  using (false) with check (false);
";

const QUEUE_HANDLER: &str = r#"import Stripe from "stripe";
import { createClient } from "@supabase/supabase-js";

const stripe = new Stripe(process.env.STRIPE_SECRET_KEY!);

export async function POST(request: Request) {
  const body = await request.text();
  const signature = request.headers.get("stripe-signature");
  if (!signature) return new Response("missing signature", { status: 400 });
  let event: Stripe.Event;
  try {
    event = stripe.webhooks.constructEvent(body, signature, process.env.STRIPE_WEBHOOK_SECRET!);
  } catch {
    return new Response("bad signature", { status: 400 });
  }
  const supabase = createClient(process.env.SUPABASE_URL!, process.env.SUPABASE_SECRET_KEY!);
  const { error } = await supabase
    .from("payment_queue")
    .upsert({ event_id: event.id, payload: event }, { onConflict: "event_id", ignoreDuplicates: true });
  return new Response(null, { status: error ? 500 : 200 });
}
"#;

const WORKER: &str = r#"import type Stripe from "stripe";
import { createClient } from "@supabase/supabase-js";

export async function applyPendingPayments() {
  const supabase = createClient(process.env.SUPABASE_URL!, process.env.SUPABASE_SECRET_KEY!);
  const { data, error } = await supabase
    .from("payment_queue")
    .select("event_id, payload")
    .eq("status", "pending")
    .limit(100);
  if (error) throw error;
  for (const row of data) {
    const session = row.payload.data.object as Stripe.Checkout.Session;
    const applied = await supabase.rpc("apply_payment", {
      p_event_id: row.event_id,
      p_user_id: session.client_reference_id,
      p_cents: session.amount_total,
    });
    // An error leaves the row pending, so the next run tries it again.
    if (applied.error) continue;
    await supabase.from("payment_queue").update({ status: "done" }).eq("event_id", row.event_id);
  }
}
"#;

const SCHEDULE: &str = r#"import { timingSafeEqual } from "node:crypto";
import { applyPendingPayments } from "../../../../lib/payments/worker";

export async function GET(request: Request) {
  const sent = Buffer.from(request.headers.get("authorization") ?? "");
  const expected = Buffer.from(`Bearer ${process.env.CRON_SECRET!}`);
  if (sent.length !== expected.length || !timingSafeEqual(sent, expected)) {
    return new Response("not allowed", { status: 401 });
  }
  await applyPendingPayments();
  return new Response(null, { status: 204 });
}
"#;

fn inspect(function: &str, rights: &str) -> Vec<ArchViolation> {
    check(&[
        (
            "supabase/migrations/0001_payment_events.sql",
            &format!("{TABLES}{function}{rights}"),
        ),
        ("app/api/webhooks/stripe/route.ts", HANDLER),
    ])
}

fn check(files: &[(&str, &str)]) -> Vec<ArchViolation> {
    let files: Vec<(String, String)> = files
        .iter()
        .map(|(path, text)| (path.to_string(), text.to_string()))
        .collect();
    let repo = RepoView {
        spec: "acme/api",
        files: &files,
        highlight_budget: camerata_checks::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    all_checkers().iter().flat_map(|c| c.check(&repo)).collect()
}

#[test]
fn the_code_after_the_fix_is_silent_with_every_check_on() {
    let vs = inspect(FUNCTION, RIGHTS);
    assert!(vs.is_empty(), "{vs:#?}");
    let invoker = FUNCTION.replace("security definer ", "");
    let vs = inspect(&invoker, RIGHTS);
    assert!(vs.is_empty(), "{vs:#?}");
}

#[test]
fn a_part_of_the_fix_that_is_left_out_is_reported() {
    let ids = |vs: Vec<ArchViolation>| vs.into_iter().map(|v| v.rule_id).collect::<Vec<_>>();
    let no_path = FUNCTION.replace(" set search_path = ''", "");
    assert_eq!(
        ids(inspect(&no_path, RIGHTS)),
        ["SUPABASE-FUNC-SEARCH-PATH-1"]
    );
    let open = "grant execute on function public.apply_payment(text, uuid, bigint) to anon;\n";
    assert_eq!(
        ids(inspect(FUNCTION, open)),
        ["SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1"]
    );
}

#[test]
fn a_handler_that_stores_the_event_for_its_own_worker_is_silent() {
    let vs = check(&[
        (
            "supabase/migrations/0001_payment_events.sql",
            &format!("{TABLES}{FUNCTION}{RIGHTS}{QUEUE_TABLE}"),
        ),
        ("app/api/webhooks/stripe/route.ts", QUEUE_HANDLER),
        ("lib/payments/worker.ts", WORKER),
        ("app/api/cron/payments/route.ts", SCHEDULE),
    ]);
    assert!(vs.is_empty(), "{vs:#?}");
}
