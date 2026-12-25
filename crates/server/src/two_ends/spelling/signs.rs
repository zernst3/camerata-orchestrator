//! The lines that may change how a name is written. They only help to find such a place: that a line
//! has no sign says nothing.

use std::sync::LazyLock;

use camerata_checks::extract::paths::is_test_path;
use regex::Regex;

fn pattern(parts: &[&str]) -> Regex {
    // The patterns are constants, held by the tests.
    #[allow(clippy::expect_used)]
    Regex::new(&format!("(?i){}", parts.join("|"))).expect("a pattern of this file")
}

/// What a line holds that changes how names are written, in the languages the lists cover and the
/// settings of their frameworks.
static SIGN: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&[
        r"alias_?generator",
        r"by_?alias",
        r"(serialization|validation)_alias",
        r"\balias\s*=",
        r"populate_by_name",
        r"data_key\s*=",
        r"humps",
        r"(de|un)?camelize",
        r"underscoreize",
        r"(camel|snake|pascal|kebab)[-_ ]?case",
        r"to[-_]?(camel|snake|pascal|kebab)",
        r"case[-_]?(converter|transform)",
        r"naming[-_]?(strateg|polic|convention)",
        r"property[-_]?naming",
        r"(map|rename|normali[sz]e|transform|convert)[-_]?keys",
        r"keys?[-_]?transform",
        r"transform[-_]?(request|response)",
        r"\btoJSON\b",
        r"res\.json\s*=",
        // What stands around every request or every answer.
        r"\b(window|globalThis)\.fetch\s*=[^=]",
        r"\bAPP_INTERCEPTOR\b",
        r"fastify[-/]autoload",
        r"\.register\(\s*autoload\b",
        r#"addHook\(\s*['"](preSerialization|onSend)"#,
        // A name of its own for one field.
        r"@JsonProperty",
        r"JsonPropertyName",
        r"@SerializedName",
        r"@Expose\(\s*\{[^}]*\bname\b",
        r#"\(.*\bsource\s*=\s*['"]"#,
        r"\brename_all\b",
        r"\bserde\(.*\brename\b",
        // `k.replace(/[A-Z]/g, ...)`, `re.sub(r'_(\w)', ...)`
        r"\b(replace(All)?|sub|gsub)\s*\(.*(?-i:\[A-Z|_\(|_\\w|_\[a-z|\[-_\]|\[_-\])",
    ])
});

/// What code does with names in general. Alone it says little, so it counts only in an interceptor.
static HANDLES_NAMES: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&[
        r"fromEntries",
        r"Object\.(entries|keys)",
        r"\.reduce\s*\(",
        r"\.items\(\)",
        r"to(Lower|Upper)Case",
        r"\.(lower|upper|title|capitalize)\(\)",
        r"\breplace(All)?\s*\(",
        r"\bsub\s*\(",
    ])
});

static INTERCEPTOR: LazyLock<Regex> = LazyLock::new(|| pattern(&[r"interceptors?\b"]));

/// An interceptor that hands the work to a function of another place.
static HANDS_ON: LazyLock<Regex> =
    LazyLock::new(|| pattern(&[r"interceptors?\..*\buse\(\s*[\w.]+\s*[,)]"]));

/// The lines an interceptor is looked at for.
const INTERCEPTOR_LINES: usize = 12;

/// The lines of a file that change names.
pub(crate) fn certain(_: &str, text: &str) -> Vec<usize> {
    let lines: Vec<&str> = text.lines().collect();
    let is_one = |at: usize| {
        let line = lines[at];
        if is_comment(line) {
            return false;
        }
        let touches_names = || {
            let near = &lines[at..lines.len().min(at + INTERCEPTOR_LINES)];
            let of_names = |l: &&str| SIGN.is_match(l) || HANDLES_NAMES.is_match(l);
            HANDS_ON.is_match(line) || near.iter().any(of_names)
        };
        SIGN.is_match(line) || (INTERCEPTOR.is_match(line) && touches_names())
    };
    let found = (0..lines.len()).filter(|at| is_one(*at));
    found.map(|at| at + 1).collect()
}

/// Tests, texts for people and lists of installed packages.
pub(crate) fn holds_no_running_code(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let is_lock = name.contains("-lock.") || name.ends_with(".lock") || name == "go.sum";
    let is_text = [".md", ".mdx", ".txt", ".rst", ".adoc"]
        .iter()
        .any(|e| name.ends_with(e));
    let is_doc = path
        .split('/')
        .any(|folder| matches!(folder, "docs" | "doc"));
    is_lock || is_text || is_doc || is_test_path(path)
}

pub(crate) fn is_comment(line: &str) -> bool {
    let line = line.trim_start();
    ["//", "/*", "* ", "*/", "# ", "<!--"]
        .iter()
        .any(|mark| line.starts_with(mark))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_one(line: &str) -> bool {
        !certain("src/a.ts", line).is_empty()
    }

    #[test]
    fn a_line_that_may_change_names_is_seen_and_plain_code_is_not() {
        for line in [
            "    model_config = ConfigDict(alias_generator=to_camel)",
            "    due: str = Field(alias='dueDate')",
            "return order.model_dump(by_alias=True)",
            "import humps",
            "const data = camelcaseKeys(r.data, { deep: true });",
            "http.interceptors.response.use(convert);",
            "  property_naming: SNAKE_CASE",
            "'DEFAULT_RENDERER_CLASSES': ['djangorestframework_camel_case.render.CamelCaseJSONRenderer']",
            "applyCaseMiddleware from 'axios-case-converter'",
            "  toJSON() { return { due_date: this.dueDate }; }",
            "k.replace(/[A-Z]/g, (c) => '_' + c.toLowerCase())",
            "k.replace(/_(\\w)/g, (_, c) => c.toUpperCase())",
            "k.replace(/_([a-z])/g, up)",
            "re.sub(r'(?<!^)([A-Z])', r'_\\1', name).lower()",
            "return renameKeys(body);",
            "normalizeKeys(r.data)",
            "normalise_keys(data)",
            "transform_keys(&:underscore)",
            "key_transform: :camel_lower",
            "  @JsonProperty(\"due_date\")",
            "  @SerializedName(\"due_date\")",
            "  @Expose({ name: 'due_date' })",
            "  [JsonPropertyName(\"due_date\")]",
            "    dueDate = serializers.DateField(source='due_date')",
            "#[serde(rename_all = \"camelCase\")]",
            "window.fetch = async (...all) => again(await real(...all));",
            "globalThis.fetch = wrap(globalThis.fetch);",
            "  providers: [{ provide: APP_INTERCEPTOR, useClass: Shape }],",
            "const autoload = require('@fastify/autoload');",
            "app.register(AutoLoad, { dir: join(__dirname, 'plugins') });",
            "app.addHook('preSerialization', shape);",
        ] {
            assert!(is_one(line), "{line}");
        }
        for line in [
            "app.get('/orders/:id', (req, res) => {",
            "  res.json({ id: 1, dueDate: 2 });",
            "import axios from 'axios';",
            "class Order(BaseModel):",
            "@app.get('/orders/{id}', response_model=Order)",
            "const slug = title.toLowerCase().replace(/[^a-z0-9]+/g, '-');",
            "text.replace('a', 'b')",
            "// the server writes snake_case",
            "const r = await window.fetch('/orders');",
            "require __DIR__.'/../vendor/autoload.php';",
            "app.addHook('onRequest', check);",
            "http.interceptors.request.use((c) => { c.headers.Authorization = token; return c; });",
        ] {
            assert!(!is_one(line), "{line}");
        }
    }

    #[test]
    fn an_interceptor_counts_for_what_its_next_lines_do() {
        let of = |body: &str| format!("http.interceptors.response.use((r) => {{\n{body}\n}});\n");
        let changes = of("  r.data = Object.fromEntries(pairs(r.data));");
        assert_eq!(certain("src/a.ts", &changes), [1]);
        assert!(certain("src/a.ts", &of("  log(r.status);")).is_empty());
    }

    #[test]
    fn tests_and_texts_do_not_count() {
        for path in [
            "README.md",
            "docs/a.ts",
            "src/a.test.ts",
            "tests/a.py",
            "package-lock.json",
        ] {
            assert!(holds_no_running_code(path), "{path}");
        }
    }
}
