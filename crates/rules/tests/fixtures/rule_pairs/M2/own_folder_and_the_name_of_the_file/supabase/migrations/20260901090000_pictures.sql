create policy "people upload to their own folder" on storage.objects
  for insert to authenticated with check (bucket_id = 'pictures' and (storage.foldername(name))[1] = (select auth.uid()::text));
