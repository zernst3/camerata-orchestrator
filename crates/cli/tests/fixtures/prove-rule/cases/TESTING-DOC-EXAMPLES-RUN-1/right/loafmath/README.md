# loafmath

Baker's percentages for Python. The flour of a dough is 100 percent, and every other ingredient is
given as a share of the flour.

```
pip install loafmath
```

```python
from loafmath import Formula, scale

country = Formula({"flour": 100, "water": 72, "salt": 2, "starter": 20})
scale(country, loaves=3, loaf_weight=900)
```

`scale` returns the grams of each ingredient, rounded to whole grams.

## Coming from version 1

`hydration(formula)` is called `water_share(formula)` since version 2, because it counts the water in
the starter as well.

## License

MIT
