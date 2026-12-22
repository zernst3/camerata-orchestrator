// Auth0's browser client as it comes: it keeps the login in memory.
import { createAuth0Client } from "@auth0/auth0-spa-js";

export const auth0 = await createAuth0Client({
  domain: import.meta.env.VITE_AUTH0_DOMAIN,
  clientId: import.meta.env.VITE_AUTH0_CLIENT_ID,
});
