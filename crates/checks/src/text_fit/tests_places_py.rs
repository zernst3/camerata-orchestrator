//! Each reason for which a broad `except` is called correct, beside the handler that only looks
//! like it, and the log lines that name a secret.

use super::*;

fn at(source: &str, line: usize) -> Fit {
    FileText::new("app/views.py", source).lint_row("BLE001", line, "")
}

/// A handler of a function that goes on after it.
fn handler(body: &str) -> Fit {
    at(
        &format!("def f():\n    try:\n        go()\n    except Exception as e:\n        {body}\n    go()\n"),
        4,
    )
}

#[test]
fn a_handler_reports_a_failure_only_when_it_says_so() {
    for correct in [
        "sys.stderr.write(str(e)); return",
        "print(e); return",
        "log.warning('x'); return",
        "return str(e)",
        "return {'error': 1}",
        "return Failed()",
        "return HttpException()",
        "return 'unavailable'",
        "return Response(404)",
        "return Response(503)",
        "return Result(ok=False)",
        "return {'success': False}",
    ] {
        assert!(matches!(handler(correct), Fit::Correct(_)), "{correct}");
    }
    for open in [
        // Nothing in the answer says that the step failed.
        "return Response(200)",
        "return Response(4040)",
        "return Response('4xx')",
        "return Result(ok=True)",
        "return Result(cached=False)",
        "return Result(False, ok)",
        "return other",
        // The word stands beside the answer, not in it.
        "retry(e); return other",
        // A bare name is no logger, and a line that goes on tells the caller nothing.
        "info(e); return other",
        "log.warning('x')",
    ] {
        assert!(matches!(handler(open), Fit::Unclear(_)), "{open}");
    }
    assert_eq!(handler("pass"), Fit::Fault);
}

/// The comment that explains a dropped error stands in the handler or right above it.
#[test]
fn a_comment_explains_only_the_handler_it_stands_at() {
    let source = |above: &str, last: &str| {
        format!("try:\n    go()\n{above}except Exception:\n    pass\n{last}")
    };
    let of = |above: &str, last: &str| {
        let source = source(above, last);
        let line = 1 + source
            .lines()
            .position(|l| l.starts_with("except"))
            .unwrap();
        at(&source, line)
    };
    let why = "# The file may be gone.\n";
    assert!(matches!(of(why, ""), Fit::Correct(_)));
    assert_eq!(of("", ""), Fit::Fault);
    assert_eq!(of("", &format!("\n\n{why}go()\n")), Fit::Fault);
    let apart = format!("    # The file may be gone.\n    more()\n");
    assert_eq!(of(&apart, ""), Fit::Fault);
}

/// The row is about the clause on its line: neither the one around it nor the one before it.
#[test]
fn the_clause_on_the_line_is_judged() {
    let source =
        "try:\n    go()\nexcept KeyError:\n    raise\nexcept Exception:\n    try:\n        \
                  stop()\n    except Exception:\n        pass\n    raise\n";
    assert_eq!(at(source, 8), Fit::Fault);
    assert!(matches!(at(source, 5), Fit::Correct(_)));
    // A line of the body is still a line of its clause.
    let source = "try:\n    go()\nexcept Exception:\n    log.error('x')\n    raise\nstop()\n";
    assert!(matches!(at(source, 5), Fit::Correct(_)));
    assert_eq!(at(source, 2), Fit::Fault);
    assert_eq!(at(source, 6), Fit::Fault);
}

fn log(path: &str, line: &str) -> Fit {
    let id = "camerata.security.taint-log-secret";
    FileText::new(path, line).semgrep_row(id, 1)
}

/// Every value of a log line has to be harmless, and a session's id opens the session.
#[test]
fn a_log_line_is_harmless_only_when_each_value_is() {
    let kind = |fit| match fit {
        Fit::Correct(_) => "correct",
        Fit::Unclear(_) => "open",
        Fit::Low(_) => "low",
        Fit::Fault => "fault",
    };
    for (wanted, line) in [
        ("correct", "log.info(len(password))"),
        ("correct", "log.info(not token)"),
        ("correct", "log.info(token is not None)"),
        ("correct", "log.info('x', token=len(token))"),
        ("open", "log.info(token_count)"),
        ("open", "log.info(_token_id_)"),
        ("open", "log.info(str(token_count))"),
        ("open", "log.info(token[-4:])"),
        ("fault", "log.info(token)"),
        ("fault", "log.info(-token)"),
        ("fault", "log.info(token[-5:])"),
        ("fault", "log.info(session_id)"),
        ("fault", "log.info(cookie_id)"),
        ("fault", "log.info(token_count, token)"),
        ("fault", "log.info(token_count, rows)"),
        ("fault", "log.info(token_count, headers)"),
        ("fault", "log.info(token_count, slice)"),
        ("fault", "log.info(token_count, text=rows)"),
        ("fault", "log.info(token=value)"),
    ] {
        assert_eq!(kind(log("app/a.py", line)), wanted, "{line}");
    }
    for (wanted, line) in [
        ("correct", "console.log(typeof token);"),
        ("correct", "console.log({ token: !!token });"),
        ("correct", "console.log(token.length);"),
        ("open", "console.log(apiKey.slice(-4));"),
        ("open", "console.log(user.sessionCount);"),
        ("fault", "console.log({ token: value });"),
        ("fault", "console.log(-token);"),
        ("fault", "console.log(password.slice(-4));"),
        ("fault", "console.log(user.sessionId);"),
    ] {
        assert_eq!(kind(log("src/a.ts", line)), wanted, "{line}");
    }
}

#[test]
fn the_switch_of_a_server_or_a_comment_is_not_the_check_of_a_client() {
    let rule = "SEC-NO-DISABLED-TLS-1";
    let of = |path: &str, source: &str| FileText::new(path, source).floor_row(rule, 1);
    let js = |source: &str| of("src/a.ts", source);
    let server = "https.createServer({ requestCert: true, rejectUnauthorized: false }, app);";
    assert!(matches!(js(server), Fit::Correct(_)));
    for fault in [
        "https.request({ requestCert: true, rejectUnauthorized: false }, app);",
        "http.get({ rejectUnauthorized: false }, app); // rejectUnauthorized",
        "const a = { rejectUnauthorized: false }; https.request(a);",
        // The server stands on the next line.
        "https.request({ rejectUnauthorized: false });\nhttps.createServer({ rejectUnauthorized: false });",
    ] {
        assert_eq!(js(fault), Fit::Fault, "{fault}");
    }
    let said = "go(); // never set rejectUnauthorized";
    assert!(matches!(js(said), Fit::Correct(_)));
    let development = "if (process.env.NODE_ENV === 'development') { process.env.NODE_TLS_REJECT_UNAUTHORIZED = '0'; }";
    assert!(matches!(js(development), Fit::Correct(_)));

    let setting = "NODE_TLS_REJECT_UNAUTHORIZED=0";
    for path in [".env.development", "app/.env.test"] {
        assert!(matches!(of(path, setting), Fit::Correct(_)), "{path}");
    }
    for path in [".env.local", "scripts/seed.sh", "tools/seed.sh"] {
        assert!(matches!(of(path, setting), Fit::Unclear(_)), "{path}");
    }
    for path in [
        ".env",
        ".env.production",
        "package.json",
        "app/scripts/seed.sh",
    ] {
        assert_eq!(of(path, setting), Fit::Fault, "{path}");
    }
}

/// Which reader a row goes to is said by the id of its check.
#[test]
fn a_row_of_yaml_goes_to_the_reader_of_yaml() {
    let of = |id: &str| FileText::new("src/a.ts", "yaml.load(text);").semgrep_row(id, 1);
    assert!(matches!(of("yaml-unsafe-load"), Fit::Unclear(_)));
    assert_eq!(of("another-check"), Fit::Fault);
}
