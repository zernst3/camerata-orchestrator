create policy "people read their own files" on storage.objects
  for select to authenticated using (bucket_id = 'files' and owner_id = (select auth.uid()::text));

create policy "people read files" on storage.objects
  for select to authenticated using (bucket_id = 'files');
