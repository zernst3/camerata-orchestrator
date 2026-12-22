export function missingFields(body, fields) {
  return fields.filter((field) => {
    const value = body?.[field];
    return value === undefined || value === null || value === "";
  });
}

export function rejectMissing(res, missing) {
  return res.status(400).json({ error: `Missing: ${missing.join(", ")}`, missing });
}

export function asyncRoute(handler) {
  return (req, res, next) => {
    Promise.resolve(handler(req, res, next)).catch(next);
  };
}
