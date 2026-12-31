//! Calls of packages that leave the object they get as it is: a logger, a database, a check. Any
//! other package may put fields into it.

use super::given::Look;
use crate::client_server::syntax::At;
use crate::message_ends::code::Maker;

/// Packages that change nothing of what they get.
const LEAVE_IT: &[&str] = &[
    "@prisma/client",
    "@supabase/supabase-js",
    "axios",
    "better-sqlite3",
    "bunyan",
    "debug",
    "drizzle-orm",
    "firebase",
    "firebase-admin",
    "ioredis",
    "joi",
    "knex",
    "log4js",
    "loglevel",
    "mysql",
    "mysql2",
    "pg",
    "pino",
    "redis",
    "uuid",
    "yup",
    "zod",
];

/// What of a package leaves it as it is, for those with other functions beside.
const SOME_LEAVE_IT: &[(&str, &[&str])] = &[
    (
        "lodash",
        &[
            "cloneDeep",
            "has",
            "isEmpty",
            "isEqual",
            "keys",
            "omit",
            "pick",
        ],
    ),
    ("mongoose", &["", "create"]),
    (
        "mongodb",
        &["findOneAndUpdate", "replaceOne", "updateMany", "updateOne"],
    ),
    ("sequelize", &["build", "create"]),
];

const GLOBAL: &[&[&str]] = &[
    &["Array", "isArray"],
    &["Boolean"],
    &["Object", "keys"],
    &["String"],
    &["structuredClone"],
];

impl Look<'_, '_, '_> {
    /// The fields that a call of a package puts into the object that it gets as its value `index`,
    /// or in another object. `None` when nobody knows them.
    pub(super) fn put_in_by_a_package(
        &self,
        call: At,
        index: Option<usize>,
    ) -> Option<&'static [&'static str]> {
        let method = self.code.method(call);
        // No other package has these.
        let is_stored = method.is_some_and(|(_, name)| name == "insertOne");
        if is_stored && index == Some(0) && !self.code.has_its_own("insertOne") {
            return Some(&["_id"]);
        }
        if let Some((package, path)) = self.code.called_from(call) {
            if package.is_empty() {
                return GLOBAL.contains(&path.as_slice()).then_some(&[]);
            }
        }
        let maker = self.code.maker(method.map_or(call, |(object, _)| object));
        let Maker::Package(package, path) = maker else {
            return None;
        };
        let name = method.map_or("", |(_, name)| name);
        // `import { pick } from "lodash"`
        let name = match (name, path.as_slice()) {
            ("", [only]) if package == "lodash" => only,
            _ => name,
        };
        let some = SOME_LEAVE_IT.iter().find(|(of, _)| *of == package);
        let leaves_it = LEAVE_IT.contains(&package.as_str())
            // The first value of a line of a log is the line itself.
            || package == "winston" && index.is_some_and(|index| index > 0)
            || package == "@nestjs/common" && path.first() == Some(&"Logger")
            || some.is_some_and(|(_, names)| names.contains(&name));
        leaves_it.then_some(&[])
    }
}
