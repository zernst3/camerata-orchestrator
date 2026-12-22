//! The one table that names an outside service from the library that talks to it. The name is the
//! one a founder knows the company by.
//!
//! A library that is not in the table is not named: the code does not say that it talks to a
//! company.

use camerata_api_types::system_map::{CodeSpot, PartKind};

use super::build::{Builder, Found};
use super::services::Services;
use crate::extract::{self, SourceLang};
use crate::model_calls::normalize_specifier;

/// One outside service.
struct Company {
    name: &'static str,
    /// Packages of npm. One that ends with `/` stands for every package of its scope.
    js: &'static [&'static str],
    /// Python modules as they are imported, the first segments.
    python: &'static [&'static str],
}

macro_rules! companies {
    ($( $name:literal: js $js:expr, python $python:expr; )+) => {
        &[ $( Company { name: $name, js: &$js, python: &$python }, )+ ]
    };
}

#[rustfmt::skip]
const COMPANIES: &[Company] = companies! {
    // Payments.
    "Stripe": js ["stripe", "@stripe/"], python ["stripe"];
    "PayPal": js ["@paypal/", "paypal-rest-sdk"], python ["paypalrestsdk", "paypalcheckoutsdk"];
    "Paddle": js ["@paddle/"], python ["paddle_billing"];
    "Lemon Squeezy": js ["@lemonsqueezy/", "lemonsqueezy.ts"], python [];
    "Mollie": js ["@mollie/"], python ["mollie"];
    "Square": js ["square", "squareup"], python ["square"];
    "Braintree": js ["braintree", "braintree-web"], python ["braintree"];
    "Adyen": js ["@adyen/"], python ["Adyen"];
    "Razorpay": js ["razorpay"], python ["razorpay"];
    "Polar": js ["@polar-sh/"], python ["polar_sdk"];
    "RevenueCat": js ["@revenuecat/", "react-native-purchases"], python [];
    "Plaid": js ["plaid", "react-plaid-link"], python ["plaid"];
    // Email and messages to people.
    "Resend": js ["resend"], python ["resend"];
    "SendGrid": js ["@sendgrid/"], python ["sendgrid"];
    "Postmark": js ["postmark"], python ["postmarker"];
    "Mailgun": js ["mailgun.js", "mailgun-js"], python ["mailgun"];
    "Mailchimp": js ["@mailchimp/"], python ["mailchimp_marketing", "mailchimp_transactional"];
    "Brevo": js ["@getbrevo/", "sib-api-v3-sdk"], python ["brevo_python", "sib_api_v3_sdk"];
    "Loops": js ["loops"], python [];
    "Mail server (SMTP)": js ["nodemailer"], python ["smtplib", "aiosmtplib"];
    "Twilio": js ["twilio", "@twilio/"], python ["twilio"];
    "Vonage": js ["@vonage/"], python ["vonage"];
    "OneSignal": js ["@onesignal/", "react-onesignal"], python ["onesignal_sdk"];
    "Slack": js ["@slack/"], python ["slack_sdk", "slack_bolt"];
    "Discord": js ["discord.js"], python ["discord"];
    "Telegram": js ["telegraf", "node-telegram-bot-api"], python ["telegram", "telebot"];
    "Intercom": js ["intercom-client", "@intercom/"], python ["intercom"];
    // Sign in.
    "Clerk": js ["@clerk/"], python ["clerk_backend_api"];
    "Auth0": js ["auth0", "@auth0/"], python ["auth0"];
    "WorkOS": js ["@workos-inc/"], python ["workos"];
    "Kinde": js ["@kinde-oss/"], python ["kinde_sdk"];
    // Models.
    "OpenAI": js ["openai", "@ai-sdk/openai"], python ["openai"];
    "Anthropic": js ["@anthropic-ai/", "@ai-sdk/anthropic"], python ["anthropic"];
    "Google AI": js ["@google/generative-ai", "@google/genai", "@ai-sdk/google"], python ["google.generativeai", "google.genai"];
    "Mistral": js ["@mistralai/", "@ai-sdk/mistral"], python ["mistralai"];
    "Cohere": js ["cohere-ai"], python ["cohere"];
    "Groq": js ["groq-sdk", "@ai-sdk/groq"], python ["groq"];
    "Replicate": js ["replicate"], python ["replicate"];
    "OpenRouter": js ["@openrouter/"], python [];
    "Hugging Face": js ["@huggingface/"], python ["huggingface_hub"];
    "ElevenLabs": js ["elevenlabs", "@elevenlabs/"], python ["elevenlabs"];
    // Errors, logs and numbers.
    "Sentry": js ["@sentry/"], python ["sentry_sdk"];
    "PostHog": js ["posthog-js", "posthog-node"], python ["posthog"];
    "Mixpanel": js ["mixpanel", "mixpanel-browser"], python ["mixpanel"];
    "Segment": js ["@segment/"], python ["segment"];
    "Datadog": js ["dd-trace", "@datadog/"], python ["ddtrace", "datadog"];
    "Google Analytics": js ["react-ga4", "react-ga"], python [];
    // Search, files and content.
    "Algolia": js ["algoliasearch", "@algolia/"], python ["algoliasearch"];
    "Pinecone": js ["@pinecone-database/"], python ["pinecone"];
    "Cloudinary": js ["cloudinary", "next-cloudinary"], python ["cloudinary"];
    "Uploadthing": js ["uploadthing", "@uploadthing/"], python [];
    "Mux": js ["@mux/"], python ["mux_python"];
    "Contentful": js ["contentful", "contentful-management"], python ["contentful"];
    "Sanity": js ["@sanity/client", "next-sanity"], python ["sanity"];
    // Other business tools.
    "HubSpot": js ["@hubspot/"], python ["hubspot"];
    "Salesforce": js ["jsforce"], python ["simple_salesforce"];
    "Shopify": js ["@shopify/shopify-api"], python ["shopify"];
    "Airtable": js ["airtable"], python ["pyairtable", "airtable"];
    "Notion": js ["@notionhq/"], python ["notion_client"];
    "GitHub": js ["@octokit/", "octokit"], python ["github"];
    "Google APIs": js ["googleapis", "@googlemaps/"], python ["googleapiclient", "googlemaps"];
    "Mapbox": js ["mapbox-gl", "@mapbox/"], python ["mapbox"];
    "DocuSign": js ["docusign-esign"], python ["docusign_esign"];
    // Platforms whose tables, files and messages are parts of their own.
    "Supabase": js ["@supabase/"], python ["supabase"];
    "Firebase": js ["firebase", "firebase-admin", "@react-native-firebase/"], python ["firebase_admin"];
    "Amazon Web Services": js ["@aws-sdk/", "aws-sdk"], python ["boto3", "aioboto3"];
    "Upstash": js ["@upstash/"], python ["upstash_redis", "qstash"];
    "Inngest": js ["inngest"], python ["inngest"];
    "Trigger.dev": js ["@trigger.dev/"], python [];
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

/// The service a Python import talks to.
pub(super) fn by_python_module(module: &str) -> Option<&'static str> {
    let is = |listed: &str| {
        module
            .strip_prefix(listed)
            .is_some_and(|r| r.is_empty() || r.starts_with('.'))
    };
    COMPANIES
        .iter()
        .find(|c| c.python.iter().any(|p| is(p)))
        .map(|c| c.name)
}

pub(super) fn read(files: &[(&str, &str, SourceLang)], services: &Services, map: &mut Builder) {
    for (path, source, lang) in files {
        for import in extract::imports(*lang, source) {
            map.work.add(1);
            if import.type_only {
                continue;
            }
            let company = match lang {
                SourceLang::Python => by_python_module(&import.specifier),
                _ => by_js_package(&import.specifier),
            };
            if let Some(name) = company {
                let line = u32::try_from(import.line).unwrap_or(u32::MAX).max(1);
                service(name, CodeSpot::new(*path, line), services, map);
            }
        }
    }
}

fn service(name: &str, at: CodeSpot, services: &Services, map: &mut Builder) {
    let seen_in = services.of(&at.path);
    map.part(Found {
        kind: PartKind::OutsideService,
        key: name,
        name,
        owner: None,
        system: None,
        at,
        seen_in,
    });
}
