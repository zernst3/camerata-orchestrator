insert into public.role_permissions (role_key, permission_key)
values ('support', 'refunds.create'), ('owner', 'refunds.create')
on conflict do nothing;
