//! The tests the text of TESTING-MEANINGFUL-ASSERTION-1 names as correct although they hold no
//! assertion call, and the near misses that stay a fault.

use super::*;

fn js(body: &str) -> Vec<ArchViolation> {
    run(&[("src/orders.test.tsx", body)])
}

fn py(source: &str) -> Vec<ArchViolation> {
    run(&[("tests/test_orders.py", source)])
}

// ── a test that shows only that nothing fails and says so in its name ──────

#[test]
fn a_test_whose_name_says_that_nothing_fails_is_correct() {
    for title in [
        "renders without crashing",
        "clicks without throwing an error",
        "does not throw",
        "doesn't crash on an empty list",
        "should not panic for a missing user",
        "never throws",
        "smoke",
        "Smoke test: opens the page",
        "completes with no exceptions",
    ] {
        let src = format!("it(\"{title}\", () => {{ total([1]); }});\n");
        assert!(js(&src).is_empty(), "{title}");
    }
    for name in [
        "test_does_not_raise",
        "test_total_without_errors",
        "test_smoke",
        "test_runs_without_crashing",
    ] {
        let src = format!("def {name}():\n    total([1])\n");
        assert!(py(&src).is_empty(), "{name}");
    }
    for name in ["does_not_panic", "total_never_panics", "smoke_test"] {
        let src = format!("#[test]\nfn {name}() {{ let _ = Order::new(); }}\n");
        assert!(run(&[("src/lib.rs", &src)]).is_empty(), "{name}");
    }
}

#[test]
fn a_test_that_only_imports_and_says_so_is_correct() {
    assert!(py("def test_import():\n    import myapp.orders\n").is_empty());
    assert!(py("def test_imports():\n    from myapp import orders\n").is_empty());
    assert!(js("it('can be imported', async () => { await import('./orders'); });\n").is_empty());
    // Here `import` is the name of a feature, and nothing checks what it did.
    assert_eq!(
        py("def test_import():\n    import_orders('a.csv')\n").len(),
        1
    );
    assert_eq!(
        js("it('imports orders', () => { load('a.csv'); });\n").len(),
        1
    );
}

#[test]
fn a_name_does_not_cover_a_test_that_runs_nothing() {
    for body in ["", "const x = 1;", "/* later */"] {
        let src = format!("it('renders without crashing', () => {{ {body} }});\n");
        assert_eq!(js(&src).len(), 1, "{body}");
    }
    assert_eq!(py("def test_does_not_raise():\n    pass\n").len(), 1);
    assert_eq!(py("def test_import():\n    pass\n").len(), 1);
    let rust = "#[test]\nfn does_not_panic() {}\n";
    assert_eq!(run(&[("src/lib.rs", rust)]).len(), 1);
}

#[test]
fn a_name_that_promises_a_result_stays_a_fault() {
    for title in [
        "computes a total",
        "shows no error for a valid order",
        "fails for an empty order",
        "returns without the deleted rows",
        "throws for a missing user",
    ] {
        let src = format!("it('{title}', () => {{ total([1]); }});\n");
        assert_eq!(js(&src).len(), 1, "{title}");
    }
}

#[test]
fn the_message_names_the_way_out() {
    let vs =
        js("import { total } from 'orders';\nit('computes a total', () => { total([1]); });\n");
    assert!(
        vs[0].message.contains("say so in its name"),
        "{}",
        vs[0].message
    );
}

// ── types, properties, skipped tests ───────────────────────────────────────

#[test]
fn a_test_of_types_is_correct() {
    let src = "it('rejects a string', () => {\n  // @ts-expect-error a total is a number\n  total('1');\n});\n";
    assert!(js(src).is_empty());
}

#[test]
fn a_property_test_is_correct() {
    let src = "from hypothesis import given, strategies as st\n\n@given(st.integers())\ndef test_total(n):\n    total(n)\n";
    assert!(py(src).is_empty());
}

#[test]
fn a_test_that_skips_itself_is_correct() {
    assert!(py("import pytest\n\ndef test_a():\n    pytest.skip('later')\n").is_empty());
    assert!(py("class TestA:\n    def test_a(self):\n        self.skipTest('later')\n").is_empty());
    assert!(
        py("import pytest\npytestmark = pytest.mark.skip\n\ndef test_a():\n    run()\n").is_empty()
    );
    assert!(js("it('a', function () { this.skip(); });\n").is_empty());
    // It runs on every other machine.
    let some =
        "import pytest\n\ndef test_a():\n    if WINDOWS:\n        pytest.skip('x')\n    run()\n";
    assert_eq!(py(some).len(), 1);
}

// ── browser tests ──────────────────────────────────────────────────────────

#[test]
fn a_browser_test_whose_steps_fail_on_a_missing_element_is_correct() {
    for body in [
        "def test_a(page):\n    page.goto('/')\n    page.click('text=Go')\n",
        "def test_a(page: Page):\n    page.get_by_role('button').click()\n",
        "def test_a(driver):\n    driver.find_element(By.ID, 'go').click()\n",
        "class TestA:\n    def test_a(self):\n        self.driver.find_element(By.ID, 'go').click()\n",
        "class TestA:\n    def test_a(self):\n        self.selenium.find_element(By.ID, 'go').click()\n",
    ] {
        assert!(py(body).is_empty(), "{body}");
    }
}

#[test]
fn a_page_object_of_an_end_to_end_test_may_hold_the_check() {
    for (path, src) in [
        (
            "cypress/e2e/login.cy.ts",
            "import LoginPage from '../pages/login';\nit('logs in', () => { LoginPage.open(); LoginPage.submit(); });\n",
        ),
        (
            "e2e/login.spec.ts",
            "import { LoginPage } from './pages/login';\nit('logs in', async () => { const p = new LoginPage(); await p.submit(); });\n",
        ),
    ] {
        assert!(run(&[(path, src)]).is_empty(), "{path}");
    }
}

// ── a check in another file ────────────────────────────────────────────────

#[test]
fn a_helper_in_another_file_that_asserts_is_followed() {
    let test = (
        "src/orders.test.ts",
        "import { runOrder } from './runOrder';\nit('totals', () => { runOrder([1]); });\n",
    );
    let asserting = (
        "src/runOrder.ts",
        "export function runOrder(x) { expect(total(x)).toBe(1); }\n",
    );
    assert!(run(&[test, asserting]).is_empty());
    // The code under test may throw: that is no check of its result.
    for body in ["return x;", "if (!x) throw new Error('x'); return x;"] {
        let source = format!("export function runOrder(x) {{ {body} }}\n");
        let vs = run(&[test, ("src/runOrder.ts", &source)]);
        assert_eq!(vs.len(), 1, "{body}");
        assert_eq!(vs[0].grade, ViolationGrade::Defect);
    }
}

#[test]
fn a_setup_file_that_checks_after_every_test_covers_the_package() {
    let test = (
        "apps/web/src/a.test.ts",
        "import { total } from 'x';\nit('a', () => { total(); });\n",
    );
    let manifest = ("apps/web/package.json", "{}");
    for setup in [
        "afterEach(() => { expect(console.error).not.toHaveBeenCalled(); });\n",
        "import failOnConsole from 'jest-fail-on-console';\nfailOnConsole();\n",
    ] {
        let vs = run(&[manifest, ("apps/web/jest.setup.ts", setup), test]);
        assert!(vs.is_empty(), "{setup}");
        let elsewhere = run(&[
            manifest,
            ("apps/api/package.json", "{}"),
            ("apps/api/jest.setup.ts", setup),
            test,
        ]);
        assert_eq!(elsewhere.len(), 1, "{setup}");
    }
    let harmless = (
        "apps/web/jest.setup.ts",
        "import '@testing-library/jest-dom';\nafterEach(() => { cleanup(); });\n",
    );
    assert_eq!(run(&[manifest, harmless, test]).len(), 1);
}

#[test]
fn a_helper_or_fixture_nobody_can_see_is_held_for_review() {
    for vs in [
        js("import { runOrder } from './gone';\nit('totals', () => { runOrder([1]); });\n"),
        js("it('totals', () => { runOrder([1]); });\n"),
        py("def test_a(httpx_mock):\n    run()\n"),
    ] {
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].grade, ViolationGrade::Review);
    }
}

#[test]
fn a_test_whose_every_call_is_seen_is_a_defect() {
    for vs in [
        js("import { total } from 'orders';\nit('totals', () => { total([1]); console.log(1); });\n"),
        js("it('totals', () => {});\n"),
        py("from myapp import total\n\ndef test_a(tmp_path, monkeypatch):\n    total(1)\n"),
        py("import pytest\nfrom myapp import total\n\n@pytest.mark.parametrize('n', [1])\ndef test_a(n):\n    total(n)\n"),
        py("import pytest\nfrom myapp import total\n\n@pytest.fixture\ndef order():\n    return 1\n\ndef test_a(order):\n    total(order)\n"),
    ] {
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].grade, ViolationGrade::Defect, "{vs:#?}");
    }
}
