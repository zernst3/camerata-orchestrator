-- The order page groups the products by these categories, in this order.
insert into public.categories (name, place) values
  ('Bread', 1),
  ('Rolls and buns', 2),
  ('Cakes', 3),
  ('Savoury', 4),
  ('Gluten free', 5);

-- The order page asks for products by category and name.
create index products_published_name on public.products (category_id, name) where published;

-- Allergens are printed on each label, so a product can't be published without them.
alter table public.products add column allergens text;
alter table public.products add constraint products_allergens_known
  check (not published or allergens is not null);

-- Something to try the order page with.
insert into public.products (category_id, name, about, price_cents, allergens, published)
select id, 'Test loaf', 'Lorem ipsum dolor sit amet.', 100, 'wheat', true
  from public.categories where name = 'Bread';
