//! The app's own key on the ways it reaches a client in the same file, and the few keys that are
//! certain stand-ins. Made-up code; every key is a fake.

use super::*;
use crate::arch_checker::ViolationGrade;

const COMPONENT: &str = "web/src/components/Assistant.tsx";

fn rows(content: &str) -> Vec<ArchViolation> {
    let files = vec![(COMPONENT.to_string(), content.to_string())];
    BrowserProviderChecker.check(&RepoView {
        spec: "acme/acme-chat",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    })
}

/// A client whose key is `key`, after the lines `above`.
fn client(above: &str, key: &str) -> String {
    format!("{above}\nconst c = new OpenAI({{ apiKey: {key}, dangerouslyAllowBrowser: true }});\n")
}

fn assert_defect(content: &str) {
    let v = rows(content);
    assert_eq!(v.len(), 1, "{content}");
    assert_eq!(
        v[0].grade,
        ViolationGrade::Defect,
        "{content}\n{}",
        v[0].message
    );
    assert_eq!(v[0].severity, SEVERITY_HIGH, "{content}");
}

fn assert_open(content: &str) {
    let v = rows(content);
    assert_eq!(v.len(), 1, "{content}");
    assert_eq!(
        v[0].grade,
        ViolationGrade::Review,
        "{content}\n{}",
        v[0].message
    );
    assert!(!v[0].message.contains("calls this correct"), "{content}");
}

#[test]
fn the_apps_key_in_a_hook_a_default_or_a_field_is_followed() {
    for (above, key) in [
        ("const [key] = useState(import.meta.env.VITE_OPENAI_API_KEY);", "key"),
        ("const [key, setKey] = React.useState<string>(import.meta.env.VITE_OPENAI_API_KEY);", "key"),
        ("const [key] = useState(() => import.meta.env.VITE_OPENAI_API_KEY ?? '');", "key"),
        ("const [key] = useState('acme-prod-4711');", "key"),
        ("const [key, setKey] = useState('');\nuseEffect(() => { setKey(import.meta.env.VITE_OPENAI_API_KEY); }, []);", "key"),
        ("const ref = useRef(import.meta.env.VITE_OPENAI_API_KEY);", "ref.current"),
        ("const ref = useRef('acme-prod-4711');", "ref.current"),
        ("const key = useMemo(() => import.meta.env.VITE_OPENAI_API_KEY, []);", "key"),
        ("const key = useMemo(() => 'acme-prod-4711', []);", "key"),
        ("const { VITE_OPENAI_API_KEY: key } = import.meta.env;", "key"),
        ("const { VITE_OPENAI_API_KEY } = import.meta.env;", "VITE_OPENAI_API_KEY"),
        ("const settings = { openai: { key: import.meta.env.VITE_OPENAI_API_KEY } };", "settings.openai.key"),
        ("const settings = { key: import.meta.env.VITE_OPENAI_API_KEY };\nconst { key } = settings;", "key"),
        ("const settings = { key: 'acme-prod-4711' };\nconst { key: mine } = settings;", "mine"),
        ("function readKey() {\n  return import.meta.env.VITE_OPENAI_API_KEY;\n}", "readKey()"),
        ("const readKey = () => import.meta.env.VITE_OPENAI_API_KEY;", "readKey()"),
    ] {
        assert_defect(&client(above, key));
    }
    for content in [
        "export function ask(key = import.meta.env.VITE_OPENAI_API_KEY) {\n  return new OpenAI({ apiKey: key, dangerouslyAllowBrowser: true });\n}\n",
        "export function Chat({ apiKey = import.meta.env.VITE_OPENAI_API_KEY }) {\n  const c = new OpenAI({ apiKey, dangerouslyAllowBrowser: true });\n}\n",
        "class Assistant {\n  key = import.meta.env.VITE_OPENAI_API_KEY;\n  make() {\n    return new OpenAI({ apiKey: this.key, dangerouslyAllowBrowser: true });\n  }\n}\n",
        "class Keys {\n  static openai = import.meta.env.VITE_OPENAI_API_KEY;\n}\nconst c = new OpenAI({ apiKey: Keys.openai, dangerouslyAllowBrowser: true });\n",
        "const [key] = useState(import.meta.env.VITE_OPENAI_API_KEY);\nfetch('https://api.openai.com/v1/responses', { headers: { Authorization: `Bearer ${key}` } });\n",
        "import { GoogleGenAI } from '@google/genai';\nconst [key] = useState(import.meta.env.VITE_GEMINI_KEY);\nconst c = new GoogleGenAI({ apiKey: key });\n",
    ] {
        assert_defect(content);
    }
}

#[test]
fn a_key_from_the_apps_own_settings_is_the_apps_key() {
    for (above, key) in [
        (
            "import { OPENAI_API_KEY } from './config';",
            "OPENAI_API_KEY",
        ),
        ("import { OPENAI_API_KEY as key } from './shared';", "key"),
        ("import config from '../config';", "config.openaiKey"),
        (
            "import * as secrets from '@/secrets';",
            "secrets.openaiToken",
        ),
        ("import { openaiKey } from './constants';", "openaiKey"),
        (
            "import './chat.css'\nimport { OPENAI_API_KEY } from './config'",
            "OPENAI_API_KEY",
        ),
        (
            "import './config'\nimport { apiKeys } from './env'",
            "apiKeys.openai",
        ),
        ("", "window.__ENV__.OPENAI_API_KEY"),
        ("", "window.OPENAI_API_KEY"),
        // The value goes out as the key, whatever the variable is called.
        ("", "import.meta.env.VITE_OPENAI_ENV"),
    ] {
        assert_defect(&client(above, key));
    }
    assert_defect("fetch('https://api.openai.com/v1/responses', { headers: { Authorization: `Bearer ${import.meta.env.VITE_OPENAI_ORG}` } });\n");
}

#[test]
fn a_key_written_in_parts_is_a_key_written_in_the_file() {
    for key in [
        "atob('YWNtZS1wcm9kLWtleQ==')",
        "['ac', 'me-', 'prod-4711'].join('')",
        "'1174-dorp-emca'.split('').reverse().join('')",
        "'acme-' + 'prod-4711'",
    ] {
        assert_defect(&client("", key));
    }
}

#[test]
fn a_public_name_says_nothing_about_a_key_that_goes_to_the_provider() {
    for content in [
        "const c = new OpenAI({ apiKey: import.meta.env.VITE_ANON_OPENAI_KEY, dangerouslyAllowBrowser: true });\n",
        "const c = new OpenAI({ baseURL: 'https://api.openai.com/v1', apiKey: import.meta.env.VITE_PUBLISHABLE_KEY, dangerouslyAllowBrowser: true });\n",
        "const BASE = 'https://api.openai.com/v1';\nconst c = new OpenAI({ baseURL: BASE, apiKey: import.meta.env.VITE_PUBLISHABLE_KEY, dangerouslyAllowBrowser: true });\n",
        "fetch('https://api.openai.com/v1/responses', { headers: { Authorization: `Bearer ${import.meta.env.VITE_ANON_KEY}` } });\n",
    ] {
        assert_defect(content);
    }
}

#[test]
fn a_literal_key_is_the_apps_unless_it_is_a_known_stand_in() {
    for base in [
        "/api/ai",
        "http://localhost:1234",
        "https://ai.example.com/v1",
        "//api.openai.com/v1",
    ] {
        assert_defect(&format!(
            "const c = new OpenAI({{ baseURL: '{base}', apiKey: 'hunter2', dangerouslyAllowBrowser: true }});\n"
        ));
    }
    // A stand-in opens nothing, and where it goes is not the app's own server.
    for base in [
        "https://ai.example.com/v1",
        "//api.openai.com/v1",
        "http://localhost.example.com",
    ] {
        assert_open(&format!(
            "const c = new OpenAI({{ baseURL: '{base}', apiKey: 'unused', dangerouslyAllowBrowser: true }});\n"
        ));
    }
}

#[test]
fn a_key_the_file_does_not_show_stays_open() {
    for (above, key) in [
        ("const [key, setKey] = useState('');", "key"),
        ("const { key } = await (await fetch('/api/session')).json();", "key"),
        ("const { key } = useSettings();", "key"),
        ("import { useKey } from './config';\nconst key = useKey();", "key"),
        ("const [key] = useState(localStorage.getItem('my-openai-key') ?? '');", "key"),
        ("const [key, setKey] = useState('');\nconst onChange = (e) => setKey(e.target.value);", "key"),
        ("const res = await fetch(`${import.meta.env.VITE_API_URL}/token`);\nconst { token } = await res.json();", "token"),
    ] {
        assert_open(&client(above, key));
    }
}

// Options that may carry a key beside the stand-in: the reason is not whole.
#[test]
fn a_client_with_an_option_that_may_hold_a_key_is_not_called_correct() {
    for option in [
        "defaultHeaders: extra",
        "defaultQuery: { key: 'acme-prod-4711' }",
        "fetch: signedFetch",
        "'default-headers': extra",
        "adminApiKey: 'acme-prod-4711'",
    ] {
        assert_open(&format!(
            "const c = new OpenAI({{ baseURL: '/api/ai', apiKey: 'unused', {option}, dangerouslyAllowBrowser: true }});\n"
        ));
    }
    let gemini = "import { GoogleGenAI } from '@google/genai';\nconst c = new GoogleGenAI({ apiKey: 'unused', httpOptions: { baseUrl: '/api/gemini', headers: extra } });\n";
    for row in rows(gemini) {
        assert!(!row.message.contains("calls this correct"), "{gemini}");
    }
}
