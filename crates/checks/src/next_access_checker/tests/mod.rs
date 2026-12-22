//! Planted cases for the access check, each with its correct twin. All names are made up.
//!
//! - [`reported`]: what must be a finding, in Next.js 15 and 16;
//! - [`silent`]: correct apps, which must give no row at all;
//! - [`supabase`]: the exception that decides whether correct apps are left alone;
//! - [`followed`]: checks and data behind helpers, clients, wrappers and other packages;
//! - [`real_shapes`]: shapes of real apps that were reported by mistake once, or hid a fault;
//! - [`edges`]: nothing, one, very many, damaged and missing files, hostile code.

mod edges;
mod followed;
mod real_shapes;
mod reported;
mod silent;
mod supabase;

use super::*;

/// A repository from `(path, text)` pairs. A `package.json` for Next.js is added when there is
/// none.
pub(super) fn repo(files: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = files
        .iter()
        .map(|(p, t)| ((*p).to_string(), (*t).to_string()))
        .collect();
    if !out.iter().any(|(p, _)| p.ends_with("package.json")) {
        out.push(("package.json".into(), PACKAGE.into()));
    }
    out
}

pub(super) const PACKAGE: &str = r#"{ "name": "acme", "dependencies": { "next": "16.0.0", "react": "19.0.0", "next-auth": "5.0.0", "@supabase/ssr": "0.6.0", "@supabase/supabase-js": "2.0.0", "@prisma/client": "6.0.0", "date-fns": "4.0.0" } }"#;

pub(super) fn inspect(files: &[(String, String)]) -> Vec<ArchViolation> {
    NextAccessChecker.check(&RepoView {
        spec: "acme/app",
        files,
    })
}

pub(super) fn run(files: &[(&str, &str)]) -> Vec<ArchViolation> {
    inspect(&repo(files))
}

/// `file:line` of every finding.
pub(super) fn faults(rows: &[ArchViolation]) -> Vec<String> {
    rows.iter()
        .filter(|r| r.grade == ViolationGrade::Defect)
        .map(|r| format!("{}:{}", r.file, r.line))
        .collect()
}

/// The text of the "not determined" rows.
pub(super) fn doubts(rows: &[ArchViolation]) -> Vec<String> {
    rows.iter()
        .filter(|r| r.grade == ViolationGrade::NotAssessed)
        .map(|r| r.message.clone())
        .collect()
}

#[track_caller]
pub(super) fn assert_fault(files: &[(&str, &str)], at: &str) -> ArchViolation {
    let rows = run(files);
    assert_eq!(faults(&rows), vec![at.to_string()], "{rows:#?}");
    assert!(doubts(&rows).is_empty(), "{rows:#?}");
    rows[0].clone()
}

#[track_caller]
pub(super) fn assert_silent(files: &[(&str, &str)]) {
    let rows = run(files);
    assert!(rows.is_empty(), "{rows:#?}");
}

/// No finding, and one row that says what was not determined and why.
#[track_caller]
pub(super) fn assert_not_determined(files: &[(&str, &str)], why: &str) -> String {
    let rows = run(files);
    assert!(faults(&rows).is_empty(), "{rows:#?}");
    let doubts = doubts(&rows);
    assert_eq!(doubts.len(), 1, "{rows:#?}");
    assert!(doubts[0].contains(why), "{:?} in {}", why, doubts[0]);
    doubts[0].clone()
}

/// `files` with one of them replaced (or added).
pub(super) fn with<'a>(
    files: &[(&'a str, &'a str)],
    path: &'a str,
    text: &'a str,
) -> Vec<(&'a str, &'a str)> {
    let mut out: Vec<(&str, &str)> = files.iter().copied().filter(|(p, _)| *p != path).collect();
    out.push((path, text));
    out
}

pub(super) const AUTH: (&str, &str) = (
    "auth.ts",
    "import NextAuth from 'next-auth';\nexport const { auth, handlers, signIn } = NextAuth({ providers: [] });\n",
);

/// Next.js 16: every address but the sign in page.
pub(super) const PROXY: (&str, &str) = (
    "proxy.ts",
    r#"import { NextResponse, type NextRequest } from 'next/server';
import { auth } from '@/auth';

export async function proxy(request: NextRequest) {
  const session = await auth();
  if (!session && !request.nextUrl.pathname.startsWith('/login')) {
    return NextResponse.redirect(new URL('/login', request.url));
  }
  return NextResponse.next();
}

export const config = { matcher: ['/((?!_next/static|_next/image|favicon.ico).*)'] };
"#,
);

/// Next.js 15: the same gate under its earlier name.
pub(super) const MIDDLEWARE: (&str, &str) = (
    "middleware.ts",
    r#"import { NextResponse, type NextRequest } from 'next/server';
import { getToken } from 'next-auth/jwt';

export async function middleware(request: NextRequest) {
  const token = await getToken({ req: request });
  if (!token) return NextResponse.redirect(new URL('/login', request.url));
  return NextResponse.next();
}

export const config = { matcher: ['/dashboard/:path*', '/api/invoices/:path*'] };
"#,
);

pub(super) const DB: (&str, &str) = (
    "lib/db.ts",
    "import { PrismaClient } from '@prisma/client';\nexport const db = new PrismaClient();\n",
);
