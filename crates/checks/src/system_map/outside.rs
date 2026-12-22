//! The one table that names an outside service from the library that talks to it or from the host of
//! its address. The name is the one a founder knows the company by.
//!
//! A library that is not in the table is not named: the code does not say that it talks to a
//! company. An address that is not in the table is shown by its host name.

use std::collections::{HashMap, HashSet};

use camerata_api_types::system_map::{
    CodeSpot, LinkKind, NotDeterminedReason, PartId, PartKind, ServiceId,
};

use super::build::{Builder, Found, Gap};
use super::code_text::CodeText;
use super::libraries::{self, takes_module, Named};
use super::requests;
use super::services::Services;
use crate::extract::{self, lang_for_path, Import, SourceLang};
use crate::model_calls::normalize_specifier;

/// One outside service.
struct Company {
    name: &'static str,
    /// Packages of npm. One that ends with `/` stands for every package of its scope.
    js: &'static [&'static str],
    /// Python modules as they are imported, the first segments.
    python: &'static [&'static str],
    /// Hosts, and every host below them.
    hosts: &'static [&'static str],
}

macro_rules! companies {
    ($( $name:literal: js $js:expr, python $python:expr, hosts $hosts:expr; )+) => {
        &[ $( Company { name: $name, js: &$js, python: &$python, hosts: &$hosts }, )+ ]
    };
}

#[rustfmt::skip]
const COMPANIES: &[Company] = companies! {
    // Payments.
    "Stripe": js ["stripe", "@stripe/"], python ["stripe"], hosts ["stripe.com"];
    "PayPal": js ["@paypal/", "paypal-rest-sdk"], python ["paypalrestsdk", "paypalcheckoutsdk"], hosts ["paypal.com"];
    "Paddle": js ["@paddle/"], python ["paddle_billing"], hosts ["paddle.com"];
    "Lemon Squeezy": js ["@lemonsqueezy/", "lemonsqueezy.ts"], python [], hosts ["lemonsqueezy.com"];
    "Mollie": js ["@mollie/"], python ["mollie"], hosts ["mollie.com"];
    "Square": js ["square", "squareup"], python ["square"], hosts ["squareup.com"];
    "Braintree": js ["braintree", "braintree-web"], python ["braintree"], hosts ["braintreegateway.com"];
    "Adyen": js ["@adyen/"], python ["Adyen"], hosts ["adyen.com"];
    "Razorpay": js ["razorpay"], python ["razorpay"], hosts ["razorpay.com"];
    "Polar": js ["@polar-sh/"], python ["polar_sdk"], hosts ["polar.sh"];
    "RevenueCat": js ["@revenuecat/", "react-native-purchases"], python [], hosts ["revenuecat.com"];
    "Plaid": js ["plaid", "react-plaid-link"], python ["plaid"], hosts ["plaid.com"];
    // Email and messages to people.
    "Resend": js ["resend"], python ["resend"], hosts ["resend.com"];
    "SendGrid": js ["@sendgrid/"], python ["sendgrid"], hosts ["sendgrid.com"];
    "Postmark": js ["postmark"], python ["postmarker"], hosts ["postmarkapp.com"];
    "Mailgun": js ["mailgun.js", "mailgun-js"], python ["mailgun"], hosts ["mailgun.net", "mailgun.com"];
    "Mailchimp": js ["@mailchimp/"], python ["mailchimp_marketing", "mailchimp_transactional"], hosts ["mailchimp.com", "mandrillapp.com"];
    "Brevo": js ["@getbrevo/", "sib-api-v3-sdk"], python ["brevo_python", "sib_api_v3_sdk"], hosts ["brevo.com", "sendinblue.com"];
    "Loops": js ["loops"], python [], hosts ["loops.so"];
    "Mail server (SMTP)": js ["nodemailer"], python ["smtplib", "aiosmtplib"], hosts [];
    "Twilio": js ["twilio", "@twilio/"], python ["twilio"], hosts ["twilio.com"];
    "Vonage": js ["@vonage/"], python ["vonage"], hosts ["vonage.com", "nexmo.com"];
    "OneSignal": js ["@onesignal/", "react-onesignal"], python ["onesignal_sdk"], hosts ["onesignal.com"];
    "Slack": js ["@slack/"], python ["slack_sdk", "slack_bolt"], hosts ["slack.com"];
    "Discord": js ["discord.js"], python ["discord"], hosts ["discord.com", "discordapp.com"];
    "Telegram": js ["telegraf", "node-telegram-bot-api"], python ["telegram", "telebot"], hosts ["telegram.org"];
    "Intercom": js ["intercom-client", "@intercom/"], python ["intercom"], hosts ["intercom.io", "intercom.com"];
    // Sign in.
    "Clerk": js ["@clerk/"], python ["clerk_backend_api"], hosts ["clerk.com", "clerk.dev", "clerk.accounts.dev"];
    "Auth0": js ["auth0", "@auth0/"], python ["auth0"], hosts ["auth0.com"];
    "WorkOS": js ["@workos-inc/"], python ["workos"], hosts ["workos.com"];
    "Kinde": js ["@kinde-oss/"], python ["kinde_sdk"], hosts ["kinde.com"];
    // Models.
    "OpenAI": js ["openai", "@ai-sdk/openai"], python ["openai"], hosts ["openai.com", "openai.azure.com"];
    "Anthropic": js ["@anthropic-ai/", "@ai-sdk/anthropic"], python ["anthropic"], hosts ["anthropic.com"];
    "Google AI": js ["@google/generative-ai", "@google/genai", "@ai-sdk/google"], python ["google.generativeai", "google.genai"], hosts ["generativelanguage.googleapis.com"];
    "Mistral": js ["@mistralai/", "@ai-sdk/mistral"], python ["mistralai"], hosts ["mistral.ai"];
    "Cohere": js ["cohere-ai"], python ["cohere"], hosts ["cohere.ai", "cohere.com"];
    "Groq": js ["groq-sdk", "@ai-sdk/groq"], python ["groq"], hosts ["groq.com"];
    "Replicate": js ["replicate"], python ["replicate"], hosts ["replicate.com"];
    "OpenRouter": js ["@openrouter/"], python [], hosts ["openrouter.ai"];
    "Hugging Face": js ["@huggingface/"], python ["huggingface_hub"], hosts ["huggingface.co"];
    "ElevenLabs": js ["elevenlabs", "@elevenlabs/"], python ["elevenlabs"], hosts ["elevenlabs.io"];
    // Errors, logs and numbers.
    "Sentry": js ["@sentry/"], python ["sentry_sdk"], hosts ["sentry.io"];
    "PostHog": js ["posthog-js", "posthog-node"], python ["posthog"], hosts ["posthog.com"];
    "Mixpanel": js ["mixpanel", "mixpanel-browser"], python ["mixpanel"], hosts ["mixpanel.com"];
    "Segment": js ["@segment/"], python ["segment"], hosts ["segment.io", "segment.com"];
    "Datadog": js ["dd-trace", "@datadog/"], python ["ddtrace", "datadog"], hosts ["datadoghq.com"];
    "Google Analytics": js ["react-ga4", "react-ga"], python [], hosts ["google-analytics.com", "googletagmanager.com"];
    // Search, files and content.
    "Algolia": js ["algoliasearch", "@algolia/"], python ["algoliasearch"], hosts ["algolia.net", "algolianet.com"];
    "Pinecone": js ["@pinecone-database/"], python ["pinecone"], hosts ["pinecone.io"];
    "Cloudinary": js ["cloudinary", "next-cloudinary"], python ["cloudinary"], hosts ["cloudinary.com"];
    "Uploadthing": js ["uploadthing", "@uploadthing/"], python [], hosts ["uploadthing.com"];
    "Mux": js ["@mux/"], python ["mux_python"], hosts ["mux.com"];
    "Contentful": js ["contentful", "contentful-management"], python ["contentful"], hosts ["contentful.com"];
    "Sanity": js ["@sanity/client", "next-sanity"], python ["sanity"], hosts ["sanity.io"];
    // Other business tools.
    "HubSpot": js ["@hubspot/"], python ["hubspot"], hosts ["hubapi.com", "hubspot.com"];
    "Salesforce": js ["jsforce"], python ["simple_salesforce"], hosts ["salesforce.com"];
    "Shopify": js ["@shopify/shopify-api"], python ["shopify"], hosts ["myshopify.com", "shopify.com"];
    "Airtable": js ["airtable"], python ["pyairtable", "airtable"], hosts ["airtable.com"];
    "Notion": js ["@notionhq/"], python ["notion_client"], hosts ["notion.com"];
    "GitHub": js ["@octokit/", "octokit"], python ["github"], hosts ["api.github.com"];
    "Google APIs": js ["googleapis", "@googlemaps/"], python ["googleapiclient", "googlemaps"], hosts ["googleapis.com"];
    "Mapbox": js ["mapbox-gl", "@mapbox/"], python ["mapbox"], hosts ["mapbox.com"];
    "DocuSign": js ["docusign-esign"], python ["docusign_esign"], hosts ["docusign.net", "docusign.com"];
    // Platforms whose tables, files and messages are parts of their own.
    "Supabase": js ["@supabase/"], python ["supabase"], hosts ["supabase.co", "supabase.com"];
    "Firebase": js ["firebase", "firebase-admin", "@react-native-firebase/"], python ["firebase_admin"], hosts ["firebaseio.com", "firebaseapp.com"];
    "Amazon Web Services": js ["@aws-sdk/", "aws-sdk"], python ["boto3", "aioboto3"], hosts ["amazonaws.com"];
    "Upstash": js ["@upstash/"], python ["upstash_redis", "qstash"], hosts ["upstash.io"];
    "Inngest": js ["inngest"], python ["inngest"], hosts ["inngest.com", "inn.gs"];
    "Trigger.dev": js ["@trigger.dev/"], python [], hosts ["trigger.dev"];
};

/// The service a JavaScript or TypeScript import talks to.
pub(super) fn by_js_package(specifier: &str) -> Option<&'static str> {
    let package = normalize_specifier(specifier);
    let is = |listed: &str| match listed.strip_suffix('/') {
        Some(scope) => package
            .strip_prefix(scope)
            .is_some_and(|r| r.starts_with('/')),
        None => package
            .strip_prefix(listed)
            .is_some_and(|r| r.is_empty() || r.starts_with('/')),
    };
    COMPANIES
        .iter()
        .find(|c| c.js.iter().any(|j| is(j)))
        .map(|c| c.name)
}

/// The service behind a host: `eu.api.mailgun.net` is Mailgun. The longest name in the table wins,
/// so the models of Google are not its maps.
pub(super) fn by_host(host: &str) -> Option<&'static str> {
    let host = host_name(host)?;
    let is = |listed: &str| {
        host.strip_suffix(listed)
            .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
    };
    COMPANIES
        .iter()
        .flat_map(|c| c.hosts.iter().map(move |h| (h.len(), c.name, *h)))
        .filter(|(_, _, listed)| is(listed))
        .max_by_key(|(length, _, _)| *length)
        .map(|(_, name, _)| name)
}

/// The name of a host with the user, the password and the port cut off. `None` when what is left
/// is no name.
pub(super) fn host_name(host: &str) -> Option<String> {
    let host = host.rsplit('@').next().unwrap_or(host);
    let host = host.split(':').next().unwrap_or(host);
    let name = host.trim_matches('.').to_ascii_lowercase();
    let fits = |c: char| c.is_alphanumeric() || matches!(c, '.' | '-' | '_');
    (!name.is_empty() && name.chars().all(fits)).then_some(name)
}

/// What the map calls the service behind a host: the company, or the host itself.
pub(super) fn named_by(host: &str) -> Option<String> {
    by_host(host)
        .map(str::to_string)
        .or_else(|| host_name(host))
}

/// The service a Python import talks to, with the module that says so.
fn by_python_import(import: &Import) -> Option<(&'static str, &'static str)> {
    COMPANIES.iter().find_map(|company| {
        let module = company.python.iter().find(|m| takes_module(import, m))?;
        Some((company.name, *module))
    })
}

/// Whether an import with the name of a company is code of the app itself.
enum Whose {
    Company,
    App,
    /// A file of that name stands beside it, and no package file says which of the two it is.
    NotClear,
}

/// What the names of modules can stand for.
struct Modules<'f> {
    /// The files of the repository by their path without the ending, and the folders.
    own: HashSet<&'f str>,
    /// Whether a package file names a library of this module, for each module asked for.
    declared: HashMap<String, bool>,
}

impl<'f> Modules<'f> {
    fn read(files: &'f [(String, String)]) -> Self {
        let mut out = HashSet::new();
        for (path, _) in files.iter().filter(|(p, _)| lang_for_path(p).is_some()) {
            let mut path = path
                .rsplit_once('.')
                .map_or(path.as_str(), |(stem, _)| stem);
            // Every folder above it, up to one that is known.
            while out.insert(path) {
                let Some((folder, _)) = path.rsplit_once('/') else {
                    break;
                };
                path = folder;
            }
        }
        Modules {
            own: out,
            declared: HashMap::new(),
        }
    }

    /// Whose `module` is when the file at `path` imports it.
    fn whose(&mut self, module: &str, path: &str, services: &Services) -> Whose {
        let first = module.split(['.', '/']).next().unwrap_or(module);
        // `squareup` gives `square` and `discord.py` gives `discord`.
        let named = first.replace('_', "-").to_lowercase();
        let declared = self.declared.entry(named).or_insert_with_key(|named| {
            let mut packages = services.manifests().flat_map(|m| m.depends_on.keys());
            packages.any(|package| package.contains(named.as_str()))
        });
        if *declared {
            return Whose::Company;
        }
        let stem = path.rsplit_once('.').map_or(path, |(stem, _)| stem);
        let has = |folder: &str| {
            let file = match folder {
                "" => first.to_string(),
                folder => format!("{folder}/{first}"),
            };
            file != stem && self.own.contains(file.as_str())
        };
        let package = services.folder_of(path);
        let src = format!("{package}/src");
        let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
        if ["", "src", package, src.as_str()].into_iter().any(has) {
            Whose::App
        } else if has(folder) {
            Whose::NotClear
        } else {
            Whose::Company
        }
    }
}

/// The services that the code names by a library or by an address, and what it names by a library
/// that no reader here follows.
pub(super) fn read(
    readable: &[(&str, &str, SourceLang)],
    files: &[(String, String)],
    services: &Services,
    named: &Named,
    map: &mut Builder,
) {
    let mut modules = Modules::read(files);
    for (path, source, lang) in readable {
        let imports = extract::imports(*lang, source);
        let python = *lang == SourceLang::Python;
        for import in &imports {
            map.work.add(1);
            if import.type_only {
                continue;
            }
            let company = if python {
                by_python_import(import)
            } else {
                let name = by_js_package(&import.specifier);
                name.map(|name| (name, import.specifier.as_str()))
            };
            let Some((name, module)) = company else {
                continue;
            };
            let line = u32::try_from(import.line).unwrap_or(u32::MAX).max(1);
            let at = CodeSpot::new(*path, line);
            match modules.whose(module, path, services) {
                Whose::Company => {
                    if !python {
                        let first = map.imported.entry(name).or_insert_with(|| at.clone());
                        if at < *first {
                            *first = at.clone();
                        }
                    }
                    part(name, at, services.of(path), map);
                }
                Whose::App => {}
                Whose::NotClear => map.gap(Gap {
                    service: services.of(path),
                    part_kind: Some(PartKind::OutsideService),
                    subject: Some(name.into()),
                    at: Some(at),
                    ..Gap::new(NotDeterminedReason::MoreThanOneFits)
                }),
            }
        }
        let text = CodeText::read(source, python);
        libraries::code((path, *lang), &imports, &text, named, services, map);
        requests::read(path, &text, python, services, map);
    }
}

/// The hosts of requests that no connection leads to: the service is in the map all the same, and
/// the map says that its use is not shown.
pub(super) fn rest(services: &Services, map: &mut Builder) {
    let mut hosts = std::mem::take(&mut map.hosts);
    hosts.sort();
    hosts.dedup_by(|b, a| a.0 == b.0);
    for (name, at) in hosts {
        if !map
            .of_name(&PartKind::OutsideService, &name, "", |_| true)
            .is_empty()
        {
            continue;
        }
        let service = services.of(&at.path);
        let part = part(&name, at.clone(), service.clone(), map);
        map.gap(Gap {
            service,
            part_kind: Some(PartKind::OutsideService),
            link_kind: Some(LinkKind::Calls),
            part,
            at: Some(at),
            ..Gap::new(NotDeterminedReason::ActionNotShown)
        });
    }
}

/// The service `name`, seen in code of `seen_in`.
pub(super) fn part(
    name: &str,
    at: CodeSpot,
    seen_in: Option<ServiceId>,
    map: &mut Builder,
) -> Option<PartId> {
    map.part(Found {
        kind: PartKind::OutsideService,
        name,
        home: "",
        system: None,
        apart: None,
        at,
        made: false,
        told_apart: None,
        seen_in,
    })
}
