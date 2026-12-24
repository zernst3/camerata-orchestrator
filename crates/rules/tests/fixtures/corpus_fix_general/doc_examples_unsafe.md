Install it from npm with `npm install slug-tools`.

```ts
import { slugify } from "slug-tools";
slugify("Hello World", "-");
```

The source of the package, `src/index.ts`:

```ts
export function toSlug(text: string, options: { separator?: string } = {}): string {
  return text.trim().toLowerCase().replace(/\s+/g, options.separator ?? "-");
}
```
