//! The fix of `ARCH-WEBHOOK-EVENT-DEDUP-1` in an app that has only the Supabase client (#1634):
//! one transaction means a database function there. The code after the fix is silent with every
//! check of the code on, and each part of the fix that is left out is reported.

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

fn inspect(function: &str, rights: &str) -> Vec<ArchViolation> {
    let files = [
        (
            "supabase/migrations/0001_payment_events.sql".to_string(),
            format!("{TABLES}{function}{rights}"),
        ),
        (
            "app/api/webhooks/stripe/route.ts".to_string(),
            HANDLER.to_string(),
        ),
    ];
    let repo = RepoView {
        spec: "acme/api",
        files: &files,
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
