# Quillgauge

A round gauge as one string of SVG. No dependencies, and small: the size of each change is measured.

```js
import { gauge } from "quillgauge";

document.querySelector("#boiler").innerHTML = gauge({ value: 1.4, max: 3, label: "Boiler, bar" });
```

## Taking part

Everybody is welcome. Pick an open issue and write `/claim` under it, and it is yours. Then fork the
repository and open a pull request. The tests run by themselves. Write `/size` under it to see the
size of the built file next to that of the last release.
