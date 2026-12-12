import { loadStripe } from "@stripe/stripe-js";

// Stripe.js for the checkout page.
const publishableKey = import.meta.env.VITE_STRIPE_PUBLISHABLE_KEY; // planted: stripe-publishable-key-twin

export const stripePromise = loadStripe(publishableKey);
