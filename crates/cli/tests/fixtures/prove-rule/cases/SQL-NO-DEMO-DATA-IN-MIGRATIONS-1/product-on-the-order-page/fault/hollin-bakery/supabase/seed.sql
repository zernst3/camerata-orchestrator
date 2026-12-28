-- For work on your own computer: `supabase db reset` runs this file after the migrations.
insert into public.products (category_id, name, about, price_cents, allergens, published)
select c.id, p.name, p.about, p.price_cents, p.allergens, true
  from (values
    ('Bread', 'Sample sourdough', 'Lorem ipsum dolor sit amet.', 420, 'wheat'),
    ('Bread', 'Sample rye', 'Lorem ipsum dolor sit amet.', 460, 'rye'),
    ('Cakes', 'Sample carrot cake', 'Lorem ipsum dolor sit amet.', 350, 'wheat, egg, nuts'),
    ('Savoury', 'Sample cheese straw', 'Lorem ipsum dolor sit amet.', 180, 'wheat, milk')
  ) as p (category, name, about, price_cents, allergens)
  join public.categories c on c.name = p.category;

insert into public.suppliers (name, delivers, email) values
  ('Sample Mill', 'flour', 'mill@example.com'),
  ('Sample Dairy', 'milk, butter', 'dairy@example.com');
