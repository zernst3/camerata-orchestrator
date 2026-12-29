//! Cron files: the times, what they run and what they ask.

use super::{compared, lines, NEXT, POST};

const MANAGE: (&str, &str) = ("manage.py", "import django");
const COMMAND: (&str, &str) = (
    "shop/management/commands/send_mails.py",
    "class Command: ...",
);
const CLEAN: (&str, &str) = ("scripts/clean_carts.py", "print(1)");
const ROUTE: (&str, &str) = ("app/api/cron/carts/route.ts", POST);

/// What is said of one line in a cron file.
fn said(path: &str, line: &str) -> Vec<String> {
    let text = format!("# m h dom mon dow command\nSHELL=/bin/bash\nMAILTO=\"\"\n\n{line}\n");
    let found = compared(&[NEXT, MANAGE, COMMAND, CLEAN, ROUTE, (path, &text)]);
    assert_eq!(found.starts.times, 1, "{path}: {line}: the time was read");
    let mut said = lines(&found);
    said.extend(
        found
            .starts
            .wrong
            .iter()
            .map(|w| format!("wrong: {}", w.name)),
    );
    said.extend(
        found
            .starts
            .wrong_times
            .iter()
            .map(|t| format!("time: {}", t.written)),
    );
    said.extend(
        found
            .starts
            .not_compared
            .iter()
            .map(|n| format!("open: {:?}", n.why)),
    );
    said.sort();
    said.dedup();
    said
}

const RIGHT: [(&str, &str); 9] = [
    ("crontab", "0 3 * * * cd /app && python manage.py send_mails"),
    ("deploy/crontab.example", "0 3 * * * /usr/bin/python3 /srv/shop/manage.py send_mails >> /var/log/a.log 2>&1"),
    ("docker/shop.cron", "*/5 * * * * python /app/scripts/clean_carts.py"),
    ("deploy/cron.d/shop", "0 3 * * 1-5 root python3 $HOME/shop/scripts/clean_carts.py --all"),
    ("crontab", "0 3 * * * curl -X POST -H \"Authorization: Bearer $KEY\" http://localhost:3000/api/cron/carts"),
    ("crontab", "0 3 * * * wget -q -O - --post-data='' http://localhost:3000/api/cron/carts"),
    ("crontab", "0 3 * * * /usr/local/bin/backup --all"),
    ("crontab", "0 3 29 2 * cd /srv/shop/scripts && ./clean_carts.py"),
    // A command of the host with the name of a folder here.
    ("crontab", "0 3 * * * /usr/bin/scripts"),
];

#[test]
fn a_right_line_gets_no_word() {
    for (path, line) in RIGHT {
        assert_eq!(said(path, line), Vec::<String>::new(), "{path}: {line}");
    }
}

#[test]
fn a_wrong_line_is_certain() {
    for (path, line, wrong) in [
        (
            "crontab",
            "0 3 * * * cd /app && python manage.py send_mail",
            "wrong: send_mail",
        ),
        (
            "deploy/cron.d/shop",
            "0 3 * * * root /usr/bin/python3 /srv/shop/manage.py sendmails",
            "wrong: sendmails",
        ),
        (
            "docker/shop.cron",
            "*/5 * * * * python /app/scripts/clean_cart.py",
            "wrong: scripts/clean_cart.py",
        ),
        (
            "crontab",
            "0 24 * * * python /app/scripts/clean_carts.py",
            "time: 0 24 * * *",
        ),
        (
            "crontab",
            "0 3 31 2 * python /app/scripts/clean_carts.py",
            "time: 0 3 31 2 *",
        ),
    ] {
        assert_eq!(said(path, line), [wrong], "{path}: {line}");
    }
}

#[test]
fn an_address_that_no_route_has() {
    let of = |command: &str| {
        let text = format!("0 3 * * * {command}\n");
        lines(&compared(&[NEXT, ROUTE, ("crontab", &text)]))
    };
    let host = "http://localhost:3000/api/cron";
    let right = of(&format!("curl -X POST {host}/carts"));
    assert_eq!(right, Vec::<String>::new());
    assert!(of(&format!("curl -X POST {host}/cart"))[0].starts_with("no route: "));
    assert!(of(&format!("wget -q -O - {host}/carts"))[0].starts_with("takes only POST"));
    // Another server that listens on this machine.
    assert_eq!(
        of("curl http://127.0.0.1:$PORT/health/live"),
        Vec::<String>::new()
    );
    // It loads a file, from wherever that is.
    assert_eq!(of("wget $HOST/tool.tar.gz"), Vec::<String>::new());
}

#[test]
fn a_file_that_may_be_there_on_the_server_stays_open() {
    for line in [
        "0 3 * * * python /app/scripts/report.py",
        "0 3 * * * python /app/scripts/clean_cart.py || true",
    ] {
        let said = said("crontab", line);
        assert_eq!(said.len(), 1, "{line}: {said:#?}");
        assert!(
            said[0].starts_with("open: ") || line.contains("||"),
            "{line}: {said:#?}"
        );
    }
}

#[test]
fn a_line_that_a_script_puts_into_the_table() {
    for (path, text) in [
        (
            "Dockerfile",
            "FROM python\nRUN echo \"0 3 * * * python /app/scripts/CLEAN\" > /etc/cron.d/shop\n",
        ),
        (
            "docker/start.sh",
            "#!/bin/sh\necho '0 3 * * * python /app/scripts/CLEAN' | crontab -\ncron -f\n",
        ),
    ] {
        for (name, wrong) in [("clean_carts.py", 0), ("clean_cart.py", 1)] {
            let text = text.replace("CLEAN", name);
            let found = compared(&[CLEAN, (path, &text)]);
            assert_eq!(found.starts.read, 1, "{path}");
            assert_eq!(found.starts.wrong.len(), wrong, "{path}: {name}");
        }
    }
}

#[test]
fn what_is_no_cron_file() {
    for (path, text) in [
        (
            "shop/crontab.py",
            "'0 24 * * * python /app/scripts/clean_cart.py'",
        ),
        (
            "docs/crontab.html",
            "0 24 * * * python /app/scripts/clean_cart.py",
        ),
        ("crontab", "# 0 24 * * * python /app/scripts/clean_cart.py"),
        ("start.sh", "echo \"0 of 3 carts are clean\""),
    ] {
        let found = compared(&[CLEAN, (path, text)]);
        assert_eq!((found.starts.times, found.starts.read), (0, 0), "{path}");
    }
}
