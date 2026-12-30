//! Times that a call of a scheduler takes in parts, not as a text of cron.

use super::compared;

fn is_wrong(path: &str, code: &str) -> bool {
    let found = compared(&[(path, code)]);
    assert!(found.starts.wrong_times.len() <= 1, "{found:#?}");
    found.starts.wrong_times.len() == 1
}

#[test]
fn an_hour_that_never_comes_in_a_call_in_python() {
    for (code, wrong, right) in [
        ("s.add_job(send, 'cron', hour=$, minute=0)", "24", "23"),
        (
            "s.add_job(send, trigger='cron', id='a', hour='$')",
            "8,24",
            "8-20/4",
        ),
        ("s.add_job(send, 'cron', month=2, day=$)", "30", "29"),
        (
            "s.add_job(send, 'cron', minute=$, timezone='UTC')",
            "60",
            "59",
        ),
        (
            "s.scheduled_job('cron', hour=$, day_of_week='mon-fri')",
            "25",
            "None",
        ),
        ("s.add_job(send, CronTrigger(hour=$))", "24", "0"),
        ("s.add_job(send, 'cron', day='$')", "32", "last"),
        (
            "import arq\ncron(send, hour=$, minute=5)",
            "{9, 24}",
            "{9, 21}",
        ),
        ("import arq\ncron(send, minute=$)", "60", "SOME"),
        ("schedule.every().day.at('$').do(send)", "24:00", "23:59"),
        (
            "schedule.every().monday.at('$', 'Europe/Paris').do(send)",
            "10:60",
            "10:59:59",
        ),
        ("schedule.every(2).hours.at('$').do(send)", ":60", ":30"),
        ("schedule.every().minute.at('$').do(send)", ":75", ":07"),
        (
            "jobs.run_daily(send, time=datetime.time(hour=$, minute=0))",
            "24",
            "23",
        ),
        ("jobs.run_daily(send, time($, 30))", "24", "0"),
    ] {
        let of = |value: &str| format!("{}\n", code.replace('$', value));
        assert!(is_wrong("app/jobs.py", &of(wrong)), "{code} {wrong}");
        assert!(!is_wrong("app/jobs.py", &of(right)), "{code} {right}");
    }
    for code in [
        "s.add_job(send, 'interval', hours=36, minutes=90)",
        "s.add_job(send, 'date', hour=24)",
        "s.add_job(send, 'cron', args=[24, 60], hour=HOUR)",
        // No call of a scheduler.
        "book.every().day.sort()\nlist.at('24:00')",
        "shift = Shift(time(24, 0))",
    ] {
        assert!(!is_wrong("app/jobs.py", &format!("{code}\n")), "{code}");
    }
}

#[test]
fn an_hour_that_never_comes_in_a_call_in_javascript() {
    for (code, wrong, right) in [
        (
            "schedule.scheduleJob({ hour: $, minute: 0 }, send);",
            "24",
            "23",
        ),
        (
            "schedule.scheduleJob('mail', { hour: 3, minute: $, tz: 'UTC' }, send);",
            "60",
            "0",
        ),
        (
            "crons.daily('mail', { hourUTC: $, minuteUTC: 0 }, internal.mail.send);",
            "24",
            "17",
        ),
        (
            "crons.monthly('mail', { day: $, hourUTC: 1, minuteUTC: 0 }, internal.mail.send);",
            "32",
            "31",
        ),
    ] {
        let of = |value: &str| format!("{}\n", code.replace('$', value));
        assert!(is_wrong("src/jobs.ts", &of(wrong)), "{code} {wrong}");
        assert!(!is_wrong("src/jobs.ts", &of(right)), "{code} {right}");
        assert!(
            !is_wrong("src/jobs.ts", &format!("// {}", of(wrong))),
            "{code}"
        );
    }
    let of_the_job = "schedule.scheduleJob(rule, () => { log({ hour: 24 }); });\n";
    assert!(!is_wrong("src/jobs.ts", of_the_job));
}
