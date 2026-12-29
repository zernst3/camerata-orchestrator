//! Settings that something else than the code of the app may read by itself: a package, a program in
//! an image, or what a page tells about. Such a name in an
//! example file is no other spelling of what the code reads: the app may need both.

use std::collections::{BTreeMap, BTreeSet};

use super::form::{Ends, MayRead, SettingName};
use super::programs::is_compose;
use crate::client_server::server::packages::Packages;
use crate::ends_shared::holds_word;

/// The start of a name (with `_` at the end) or the whole of it, and what the package that reads it
/// has in its own name. Looked up in the code of the newest packages on PyPI and npm, 2026-12-29:
/// `stripe`, `supabase`, `redis` and `nodemailer` read no setting of an app.
const READ_BY: &[(&str, &[&str])] = &[
    ("ALGOLIA_API_KEY", &["algoliasearch"]),
    ("ALGOLIA_APP_ID", &["algoliasearch"]),
    ("ANTHROPIC_", &["anthropic"]),
    ("AUTH_", &["next-auth", "@auth/", "better-auth"]),
    ("AWS_", &["aws", "boto"]),
    ("AZURE_", &["azure", "openai"]),
    ("BETTER_AUTH_", &["better-auth"]),
    ("BLOB_", &["@vercel/blob"]),
    ("CELERY_", &["celery"]),
    ("CLERK_", &["clerk"]),
    ("CLOUDINARY_", &["cloudinary"]),
    ("COHERE_API_KEY", &["cohere"]),
    ("CO_API_KEY", &["cohere"]),
    ("DATABASE_URL", &["prisma", "better-auth"]),
    ("DISCORD_TOKEN", &["discord.js"]),
    ("DJANGO_SETTINGS_MODULE", &["django"]),
    ("DJANGO_SUPERUSER_", &["django"]),
    ("FLASK_", &["flask"]),
    ("FORWARDED_ALLOW_IPS", &["gunicorn", "uvicorn"]),
    ("GCLOUD_PROJECT", &["google", "firebase"]),
    ("GEMINI_API_KEY", &["genai", "langsmith"]),
    ("GOOGLE_API_KEY", &["genai", "google"]),
    ("GOOGLE_APPLICATION_CREDENTIALS", &["google", "firebase"]),
    ("GOOGLE_CLOUD_", &["google", "genai", "firebase", "openai"]),
    ("GOOGLE_GENAI_", &["genai"]),
    ("GOOGLE_GENERATIVE_AI_API_KEY", &["@ai-sdk/google"]),
    ("GROQ_", &["groq"]),
    ("GUNICORN_", &["gunicorn"]),
    ("HF_", &["huggingface", "transformers", "datasets"]),
    ("KV_", &["@vercel/kv", "@upstash/redis"]),
    ("LANGCHAIN_", &["langchain", "langsmith", "langgraph"]),
    ("LANGFUSE_", &["langfuse"]),
    ("LANGSMITH_", &["langchain", "langsmith", "langgraph"]),
    ("LITELLM_", &["litellm"]),
    ("LOGFIRE_", &["logfire"]),
    ("MISTRAL_API_KEY", &["mistral"]),
    ("NEXTAUTH_", &["next-auth"]),
    ("NEXT_PUBLIC_CLERK_", &["clerk"]),
    ("NUXT_", &["nuxt"]),
    ("OLLAMA_", &["ollama"]),
    ("OPENAI_", &["openai"]),
    (
        "OTEL_",
        &["opentelemetry", "logfire", "langfuse", "langsmith"],
    ),
    ("PG", &["pg", "postgres", "psycopg", "asyncpg", "django"]),
    ("PINECONE_", &["pinecone"]),
    ("POSTGRES_URL", &["@vercel/postgres"]),
    ("REPLICATE_", &["replicate"]),
    ("RESEND_", &["resend"]),
    ("SENDGRID_API_KEY", &["sendgrid"]),
    ("SENTRY_", &["sentry"]),
    ("SLACK_", &["slack-bolt", "slack_bolt"]),
    ("TAVILY_", &["tavily"]),
    ("TOGETHER_", &["together"]),
    ("TURBO_", &["turbo"]),
    ("TWILIO_", &["twilio", "sendgrid"]),
    ("UPSTASH_", &["upstash"]),
    ("UVICORN_", &["uvicorn"]),
    ("WEB_CONCURRENCY", &["uvicorn", "gunicorn"]),
];

/// Whether the file at `path` lists packages of Python.
fn lists_packages(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path);
    matches!(
        file,
        "pyproject.toml" | "setup.py" | "setup.cfg" | "Pipfile"
    ) || (file.starts_with("requirements") && file.ends_with(".txt"))
        || (path.contains("requirements/") && file.ends_with(".txt"))
}

/// Packages that read no setting of an app, though a setting often has their name.
const READ_NONE: [&str; 11] = [
    "allauth",
    "discord.py",
    "ioredis",
    "mongoose",
    "nodemailer",
    "python-telegram-bot",
    "redis",
    "sqlalchemy",
    "stripe",
    "supabase",
    "telegram",
];

/// The packages the repository uses, in small letters.
fn used(files: &[(String, String)], packages: &Packages) -> BTreeSet<String> {
    let is_part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '@' | '/');
    let of_python = files.iter().filter(|(path, _)| lists_packages(path));
    let of_python = of_python.flat_map(|(_, text)| text.split(|c| !is_part(c)));
    let of_node = packages.all().iter();
    let of_node = of_node.flat_map(|p| p.uses.iter().map(String::as_str));
    of_node
        .chain(of_python)
        .map(str::to_ascii_lowercase)
        .collect()
}

/// Whether a compose file hands a whole file of settings to a program in an image.
fn hands_to_image((path, text): &(String, String)) -> bool {
    is_compose(path) && text.contains("env_file") && text.contains("image:")
}

/// Whether a line of a page says something about `name`, more than its place in a list.
fn is_told(line: &str, name: &str) -> bool {
    let is_list = line.trim_start().starts_with(['|', '-', '*', '#', '+']);
    !is_list
        && line.trim().contains(' ')
        && holds_word(line, name, &['_'])
        && !line.contains(&format!("{name}="))
}

pub(super) fn read(files: &[(String, String)], packages: &Packages, ends: &mut Ends) {
    let used = used(files, packages);
    let has = |signs: &[&str]| used.iter().any(|n| signs.iter().any(|s| n.contains(s)));
    let known = READ_BY.iter().filter(|(_, signs)| has(signs));
    let known: Vec<&str> = known.map(|(start, _)| *start).collect();
    // `MLFLOW_TRACKING_URI` beside a package `mlflow`, which the table above doesn't know.
    let others = used
        .iter()
        .filter(|name| !READ_NONE.iter().any(|none| name.contains(none)));
    let words: BTreeSet<&str> = others
        .flat_map(|name| name.split(|c: char| !c.is_ascii_alphanumeric()))
        .filter(|word| word.len() >= 4)
        .collect();
    let of_a_package = |name: &str| {
        let first = name.split('_').next().unwrap_or(name).to_ascii_lowercase();
        words.contains(first.as_str())
            || known.iter().any(|start| {
                let is_start = start.ends_with('_') || *start == "PG";
                (is_start && name.starts_with(start)) || name == *start
            })
    };
    let in_image = files.iter().any(hands_to_image);
    let pages = files.iter().filter(|(path, _)| path.ends_with(".md"));
    let pages: Vec<&str> = pages.map(|(_, text)| text.as_str()).collect();
    let told = |name: &str| {
        let mut with = pages.iter().filter(|text| text.contains(name));
        with.any(|text| text.lines().any(|line| is_told(line, name)))
    };
    let names: BTreeSet<&SettingName> = ends.sets.iter().map(|s| &s.name).collect();
    let mut found = BTreeMap::new();
    for name in names {
        let may = match name.as_str() {
            name if of_a_package(name) => MayRead::Package,
            _ if in_image => MayRead::Image,
            name if told(name) => MayRead::Page,
            _ => continue,
        };
        found.insert(name.clone(), may);
    }
    ends.may_read = found;
}
