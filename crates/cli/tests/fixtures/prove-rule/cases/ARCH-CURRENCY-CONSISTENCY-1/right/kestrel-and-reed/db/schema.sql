-- Kestrel & Reed sells woodcut prints from a studio in Ghent and a gallery in Kyoto.

CREATE TABLE prints (
  slug text PRIMARY KEY CHECK (slug ~ '^[a-z0-9-]{1,80}$'),
  title text NOT NULL CHECK (char_length(title) BETWEEN 1 AND 160),
  artist text NOT NULL CHECK (char_length(artist) BETWEEN 1 AND 120),
  on_sale boolean NOT NULL DEFAULT true
);

-- What a print costs in each currency, as it stands on the label: 48.50 euros or 7800 yen.
CREATE TABLE print_prices (
  print_slug text NOT NULL REFERENCES prints (slug),
  currency text NOT NULL CHECK (currency IN ('eur', 'jpy')),
  price numeric(10, 2) NOT NULL CHECK (price > 0),
  shipping numeric(10, 2) NOT NULL CHECK (shipping >= 0),
  PRIMARY KEY (print_slug, currency)
);

CREATE TABLE orders (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  print_slug text REFERENCES prints (slug),
  gift_card_euros integer CHECK (gift_card_euros BETWEEN 10 AND 500),
  currency text NOT NULL CHECK (currency IN ('eur', 'jpy')),
  status text NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'paid')),
  -- What Stripe reports, in the smallest unit of the currency.
  paid_minor_units bigint CHECK (paid_minor_units >= 0),
  payment_intent text UNIQUE,
  created_at timestamptz NOT NULL DEFAULT now(),
  paid_at timestamptz,
  CHECK ((print_slug IS NULL) <> (gift_card_euros IS NULL)),
  CHECK (gift_card_euros IS NULL OR currency = 'eur')
);

CREATE INDEX orders_paid_idx ON orders (paid_at) WHERE status = 'paid';
