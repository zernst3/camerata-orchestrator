export default defineNuxtConfig({
  compatibilityDate: "2025-06-01",
  typescript: { strict: true },
  app: {
    head: {
      htmlAttrs: { lang: "en" },
      titleTemplate: "%s | Kestrel Valley Tours",
    },
  },
  routeRules: {
    "/**": { headers: { "X-Content-Type-Options": "nosniff", "X-Frame-Options": "DENY" } },
  },
  hooks: {
    "build:manifest": (manifest) => {
      for (const part of Object.values(manifest)) part.dynamicImports = [];
    },
  },
});
