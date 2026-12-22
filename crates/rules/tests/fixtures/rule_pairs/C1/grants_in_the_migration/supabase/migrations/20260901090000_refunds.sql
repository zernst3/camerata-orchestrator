insert into public.permissions (key, label)
values ('refunds.create', 'Pay money back')
on conflict (key) do nothing;

insert into public.role_permissions (role_key, permission_key)
values ('support', 'refunds.create'), ('owner', 'refunds.create')
on conflict do nothing;

insert into storage.buckets (id, name, public, file_size_limit, allowed_mime_types)
values ('receipts', 'receipts', false, 5242880, array['application/pdf'])
on conflict (id) do nothing;
