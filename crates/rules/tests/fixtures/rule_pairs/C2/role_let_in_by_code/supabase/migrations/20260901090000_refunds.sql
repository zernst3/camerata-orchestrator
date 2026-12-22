insert into public.permissions (key, label)
values ('refunds.create', 'Pay money back')
on conflict (key) do nothing;
