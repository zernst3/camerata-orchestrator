create table public.order_members (
  order_id bigint not null,
  user_id uuid not null references auth.users (id) on delete cascade,
  primary key (order_id, user_id)
);

create index order_members_user_id_idx on public.order_members (user_id);

alter table public.order_members enable row level security;

create policy "people read their own orders" on public.order_members
  for select to authenticated using (user_id = (select auth.uid()));

create policy "members join the channel of their order" on realtime.messages
  for select to authenticated using (
    exists (
      select 1 from public.order_members m
      where m.user_id = (select auth.uid())
        and 'order:' || m.order_id::text = (select realtime.topic())
    )
  );
