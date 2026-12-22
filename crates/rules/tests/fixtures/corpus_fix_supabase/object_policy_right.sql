create policy "upload to own folder" on storage.objects
  for insert to authenticated
  with check (
    bucket_id = 'documents'
    and (storage.foldername(name))[1] = (select auth.jwt()->>'sub')
  );

create policy "delete own files" on storage.objects
  for delete to authenticated
  using (bucket_id = 'documents' and owner_id = (select auth.uid()::text));
