export const publicKeys = {
  supabase: process.env.NEXT_PUBLIC_SUPABASE_ANON_KEY,
  payments: process.env.NEXT_PUBLIC_STRIPE_PUBLISHABLE_KEY,
  // Restricted to Firebase services in the Google Cloud console.
  firebase: process.env.NEXT_PUBLIC_FIREBASE_API_KEY,
  formCheck: process.env.NEXT_PUBLIC_TURNSTILE_SITE_KEY,
};
