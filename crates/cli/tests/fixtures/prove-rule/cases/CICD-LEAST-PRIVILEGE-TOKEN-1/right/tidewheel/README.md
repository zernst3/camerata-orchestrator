# Tidewheel

The height of the tide between two entries of a tide table, by the rule of twelfths. Good enough to
plan a trip over a sand bar, and no replacement for the harbour master.

```ts
import { heightAt } from "tidewheel";

heightAt({ at: lowWater, height: 0.6 }, { at: highWater, height: 4.2 }, new Date());
```

Every push to `main` tests the package and puts the reference on the project's page. A tag such as
`v1.6.2` also makes a release with the package attached.
