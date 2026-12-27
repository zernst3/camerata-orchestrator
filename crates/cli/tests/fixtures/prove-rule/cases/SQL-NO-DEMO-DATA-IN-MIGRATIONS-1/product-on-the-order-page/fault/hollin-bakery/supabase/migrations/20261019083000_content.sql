-- The order page groups the products by these categories, in this order.
insert into public.categories (name, place) values
  ('Bread', 1),
  ('Rolls and buns', 2),
  ('Cakes', 3),
  ('Savoury', 4),
  ('Gluten free', 5);

-- The order page asks for products by category and name.
create index products_published_name on public.products (category_id, name) where published;

-- What a product weighs, for the label. The bakery adds it for the old products one by one.
alter table public.products
  add column weight_grams integer check (weight_grams > 0);

-- Something to try the order page with.
insert into public.products (category_id, name, about, price_cents, allergens, published)
select id, 'Test loaf', 'Lorem ipsum dolor sit amet.', 100, 'wheat', true
  from public.categories where name = 'Bread';
