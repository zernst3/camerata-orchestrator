create policy "people upload pictures" on storage.objects
  for insert to authenticated with check (bucket_id = 'pictures');
