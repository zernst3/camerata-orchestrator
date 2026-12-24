const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

export function isUuid(value) {
  return typeof value === "string" && UUID.test(value);
}

// For router.param("id", ...): a malformed id finds nothing, as an unknown one does, instead of
// reaching the database and failing there.
export function uuidParam(req, res, next, value) {
  if (!isUuid(value)) return res.status(404).json({ error: "Not found." });
  next();
}

const EMAIL = /^[^\s@]+@[^\s@]+\.[^\s@]+$/;

// The one form of an email address the API stores and looks up.
export function normalEmail(value) {
  return String(value).trim().toLowerCase();
}

export function isEmail(value) {
  return typeof value === "string" && value.length <= 254 && EMAIL.test(value.trim());
}

// Text a field may hold: a string, not only spaces, at most `max` characters.
export function isText(value, max) {
  return typeof value === "string" && value.trim() !== "" && value.length <= max;
}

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
