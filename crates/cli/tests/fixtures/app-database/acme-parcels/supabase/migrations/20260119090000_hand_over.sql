create function hand_over(p_parcel uuid, p_courier uuid) returns void
language sql
security invoker
as $$
  update parcels set courier_id = p_courier where id = p_parcel;
$$;
