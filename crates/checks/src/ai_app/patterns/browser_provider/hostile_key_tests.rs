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
    assert_eq!(v[0].severity, SEVERITY_CRITICAL, "{content}");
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
    // A stand-in that goes anywhere but to the app's own server opens something there.
    for base in [
        "https://ai.example.com/v1",
        "https://api.openai.com/v1",
        "//api.openai.com/v1",
        "http://localhost.example.com",
        "http://localhost:11434.example.com",
    ] {
        assert_defect(&format!(
            "const c = new OpenAI({{ baseURL: '{base}', apiKey: 'unused', dangerouslyAllowBrowser: true }});\n"
        ));
    }
}

/// The file names a source and does not show what it gives, so nothing says that the key is not
/// the app's.
#[test]
fn a_key_from_a_place_that_is_not_read_whole_is_the_apps_key() {
    for (above, key) in [
        // What another file of the app exports ships with the app, whatever it is called.
        ("import { openaiKey } from './openai';", "openaiKey"),
        ("import { ai } from './openai';", "ai.value"),
        ("import ai, { model } from './openai';", "ai"),
        ("const { mine } = require('./openai');", "mine"),
        (
            "import { useKey } from './config';\nconst key = useKey();",
            "key",
        ),
        ("const { key } = useSettings();", "key"),
        // No binding at all: a global of the page.
        ("", "openaiKey"),
        ("", "globalThis.settings.openai"),
        // A setting inside an object, a callback, a reducer.
        (
            "const cfg = { ai: { key: import.meta.env.VITE_OPENAI_KEY } };",
            "cfg.ai.key",
        ),
        (
            "const key = useCallback(() => import.meta.env.VITE_OPENAI_KEY, []);",
            "key()",
        ),
        (
            "const [s] = useReducer(r, { key: import.meta.env.VITE_OPENAI_KEY });",
            "s.key",
        ),
        ("const env = import.meta.env;", "env.VITE_OPENAI_KEY"),
        // A state that something else fills.
        (
            "const [key, setKey] = useState('');\nloadKey(setKey);",
            "key",
        ),
        (
            "const [key, setKey] = useState('');\nloadKey().then((k) => setKey(k));",
            "key",
        ),
        (
            "const ref = useRef('');\nref.current = openaiKey;",
            "ref.current",
        ),
        // The app fills the browser's storage itself.
        (
            "localStorage.setItem('ai', import.meta.env.VITE_OPENAI_KEY);",
            "localStorage.getItem('ai')",
        ),
        ("const key = localStorage.getItem('ai') ?? fallback;", "key"),
        // A response with the app's key behind it.
        (
            "const key = await fetch('/api/token').then((r) => r.text()).catch(() => ownKey);",
            "key",
        ),
        (
            "const data = await (await fetch('/api/token')).json();\ndata.key ||= ownKey;",
            "data.key",
        ),
        (
            "const data = await (await fetch('/api/token')).json();\nObject.assign(data, own);",
            "data.key",
        ),
        (
            "let key = await (await fetch('/api/token')).text();\nkey ||= ownKey;",
            "key",
        ),
        ("", "signedIn ? userKey : ownKey"),
        // The statement goes on in the next line.
        (
            "const key = localStorage.getItem('ai')\n  || ownKey;",
            "key",
        ),
        (
            "const key = localStorage.getItem('ai') ||\n  ownKey;",
            "key",
        ),
        (
            "const key = await fetch('/api/token')\n  .then(() => ownKey);",
            "key",
        ),
        ("const [key] = useState('') || [ownKey];", "key"),
        ("const [key] = useState(() => { return ownKey; });", "key"),
        (
            "const { ai: { key } } = await (await fetch('/api/settings')).json();",
            "key",
        ),
        ("let key = '';\n({ key } = settings);", "key"),
        ("let key = '';\n[key] = keys;", "key"),
        ("let key = '';\nfor (key of keys) {}", "key"),
        ("for (const key of keys) {}", "key"),
        (
            "const [key, setKey] = useState('');\nuseEffect(() => { setKey(settings.key); }, []);",
            "key",
        ),
        (
            "const [key, setKey] = useState('');\nconst fill = setKey;",
            "key",
        ),
        (
            "const { key = ownKey } = await (await fetch('/api/token')).json();",
            "key",
        ),
        (
            "const key = sessionStorage.getItem('ai');\nsessionStorage['setItem']('ai', ownKey);",
            "key",
        ),
    ] {
        assert_defect(&client(above, key));
    }
    for content in [
        // The file calls its own function with the app's key.
        "const make = (key) => new OpenAI({ apiKey: key, dangerouslyAllowBrowser: true });\nexport const c = make(ownKey);\n",
        "function Chat({ userKey }) {\n  const c = new OpenAI({ apiKey: userKey, dangerouslyAllowBrowser: true });\n}\nexport const App = () => <Chat userKey={ownKey} />;\n",
        "loadKey().then((key) => new OpenAI({ apiKey: key, dangerouslyAllowBrowser: true }));\n",
        "export function Chat({ userKey } = defaults) {\n  const c = new OpenAI({ apiKey: userKey, dangerouslyAllowBrowser: true });\n}\n",
        "export function Chat(userKey: string = ownKey) {\n  const c = new OpenAI({ apiKey: userKey, dangerouslyAllowBrowser: true });\n}\n",
        "const make = ({ key = '' }) => new OpenAI({ apiKey: key, dangerouslyAllowBrowser: true });\nmake({ key: ownKey });\n",
        "const make = (key = '') => new OpenAI({ apiKey: key, dangerouslyAllowBrowser: true });\nmake(ownKey);\n",
        "class Ai {\n  make(key) {\n    return new OpenAI({ apiKey: key, dangerouslyAllowBrowser: true });\n  }\n}\nnew Ai().make(ownKey);\n",
        "const make = key => new OpenAI({ apiKey: key, dangerouslyAllowBrowser: true });\nmake(ownKey);\n",
        // Another option may carry the key.
        "import { opts } from './o';\nexport const c = new OpenAI({ baseURL: '/api/ai', dangerouslyAllowBrowser: true, ...opts });\n",
        "export const make = (userKey) => new OpenAI({ apiKey: userKey, ...opts, dangerouslyAllowBrowser: true });\n",
        "export const make = (userKey) => new OpenAI({ apiKey: userKey, defaultHeaders: extra, dangerouslyAllowBrowser: true });\n",
        "export const c = new OpenAI({ dangerouslyAllowBrowser: true });\n",
        "const opts = { apiKey: 'unused' };\nopts.dangerouslyAllowBrowser = true;\nexport const c = new OpenAI(opts);\n",
    ] {
        assert_defect(content);
    }
}

#[test]
fn a_key_the_file_does_not_show_stays_open() {
    for (above, key) in [
        ("const [key, setKey] = useState('');", "key"),
        ("const { key } = await (await fetch('/api/session')).json();", "key"),
        ("const [key] = useState(localStorage.getItem('my-openai-key') ?? '');", "key"),
        ("const [key, setKey] = useState('');\nconst onChange = (e) => setKey(e.target.value);", "key"),
        ("const [key, setKey] = useState<string | null>(null);\nuseEffect(() => { const saved = localStorage.getItem('ai'); if (saved) setKey(saved); }, []);\nconst field = <input value={key} onChange={(e) => setKey(e.target.value.trim())} />;\nconst list = items.map((i) => <li key={i.id} />);", "key"),
        ("const ref = useRef('');\nconst field = <input onChange={(e) => { ref.current = e.target.value; }} />;", "ref.current"),
        ("const save = () => localStorage.setItem('ai', key);\nconst [key, setKey] = useState(sessionStorage.getItem('ai') || '');\nconst field = <KeyInput onChange={setKey} />;", "key!"),
        ("const res = await fetch(`${import.meta.env.VITE_API_URL}/token`);\nconst { token } = await res.json();", "token"),
    ] {
        assert_open(&client(above, key));
    }
    for content in [
        "export default function Chat({ apiKey: mine, model }: { apiKey: string; model: string }) {\n  const c = new OpenAI({ apiKey: mine, dangerouslyAllowBrowser: true });\n}\n",
        "const Chat: FC<Props> = ({ apiKey }) => {\n  const c = new OpenAI({ apiKey, dangerouslyAllowBrowser: true });\n};\nexport default Chat;\n",
        "export async function ask(props: Props): Promise<string> {\n  const { apiKey } = props;\n  const c = new OpenAI({ apiKey, dangerouslyAllowBrowser: true });\n}\n",
    ] {
        assert_open(content);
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
        assert_defect(&format!(
            "const c = new OpenAI({{ baseURL: '/api/ai', apiKey: 'unused', {option}, dangerouslyAllowBrowser: true }});\n"
        ));
    }
    // The client of the app's own server gets another key or address later.
    for later in [
        "c['baseURL'] = provider;",
        "const d = c.withOptions({ apiKey: ownKey });",
        "Object.assign(c, { baseURL: provider });",
        "c.responses.create(body, { headers: { Authorization: ownKey } });",
    ] {
        assert_defect(&format!(
            "const c = new OpenAI({{ baseURL: '/api/ai', apiKey: 'unused', dangerouslyAllowBrowser: true }});\n{later}\n"
        ));
    }
    let gemini = "import { GoogleGenAI } from '@google/genai';\nconst c = new GoogleGenAI({ apiKey: 'unused', httpOptions: { baseUrl: '/api/gemini', headers: extra } });\n";
    for row in rows(gemini) {
        assert!(!row.message.contains("calls this correct"), "{gemini}");
    }
}
