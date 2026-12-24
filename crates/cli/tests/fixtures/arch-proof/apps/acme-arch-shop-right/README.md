# Acme Shop

The Acme online shop: a catalog, a cart and checkout, customer accounts with order history and
returns, and an admin area for orders and products.

Built with Next.js (App Router) and Supabase, deployed on Vercel. Card payments go through
Paylane and email through Postbird.

## Running locally

1. Copy `.env.example` to `.env.local` and fill in the values.
2. `npm install`
3. `npx supabase db reset` to apply the migrations.
4. `npm run dev`

The computer in the packing room runs a small server of its own, see `services/packing-desk`.
