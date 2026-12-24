"""What a mechanic does with each kind of machine."""

USUAL = ["look at it", "write down what is worn"]

EXTRA = {
    "bike": ["check the brakes", "oil the chain"],
    "mower": ["sharpen the blade", "change the oil"],
    "sewing": ["clean the hook", "sew a seam as a test"],
}


def plan_for(kind: str) -> list[str]:
    """Each plan starts out from the usual steps and gets its own ones on top."""
    steps = USUAL
    steps += EXTRA.get(kind, [])
    return steps
