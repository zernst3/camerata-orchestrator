//! What schedules start by a name, and their times: each fault with a correct twin, and what the
//! files don't show.

use super::{compared, compared_in};
use crate::schedule_ends::form::Comparison;
use crate::schedule_ends::starts::Thing;

fn said(found: &Comparison) -> Vec<String> {
    let starts = &found.starts;
    assert_eq!(
        starts.read,
        starts.agree + starts.elsewhere + starts.wrong.len() + starts.not_compared.len(),
        "every start is counted once: {found:#?}"
    );
    let open = starts.not_compared.iter().map(|n| {
        let name = n.address.as_deref().unwrap_or_default();
        format!("open: {name}: {}", n.why.words())
    });
    starts.sentences().chain(open).collect()
}

/// The result with `name` in the place of `$NAME`.
fn with(files: &[(&str, &str)], name: &str) -> Vec<String> {
    let files: Vec<(&str, String)> = files
        .iter()
        .map(|(path, text)| (*path, text.replace("$NAME", name)))
        .collect();
    let files: Vec<(&str, &str)> = files.iter().map(|(p, t)| (*p, t.as_str())).collect();
    said(&compared(&files))
}

/// `wrong` is a fault, said with all of `words`, and `right` is none.
fn differs(files: &[(&str, &str)], wrong: &str, right: &str, words: &[&str]) {
    let found = with(files, wrong);
    let [line] = found.as_slice() else {
        panic!("{wrong}: {found:?}");
    };
    assert!(!line.starts_with("open"), "{line}");
    for word in words {
        assert!(line.contains(word), "{word} in {line}");
    }
    assert!(
        with(files, right).is_empty(),
        "{right}: {:?}",
        with(files, right)
    );
}

const TASKS: (&str, &str) = (
    "shop/orders/tasks.py",
    "from celery import shared_task\n\n@shared_task\ndef send_reports():\n    pass\n\n\
     @shared_task(name='orders.clean')\ndef clean_up():\n    pass\n\ndef plain_job():\n    pass\n",
);
const PACKAGES: [(&str, &str); 3] = [
    ("shop/__init__.py", ""),
    ("shop/orders/__init__.py", ""),
    ("requirements.txt", "celery\nacme-jobs\n"),
];

#[test]
fn a_task_of_a_list_of_schedules() {
    let list = "BEAT = {'a': {'task': '$NAME', 'schedule': 60.0}}\n";
    let mut files = vec![TASKS, ("shop/settings.py", list)];
    files.extend(PACKAGES);
    let right = "shop.orders.tasks.send_reports";
    for (wrong, words) in [
        (
            "shop.orders.tasks.send_report",
            ["no code has the task", "tasks.py:4"],
        ),
        (
            "shop.orders.task.send_reports",
            ["no code has the task", "tasks.py:4"],
        ),
        // Its decorator gives it another name.
        (
            "shop.orders.tasks.clean_up",
            ["no code has the task", "tasks.py:8"],
        ),
        ("orders.cleann", ["no code has the task", "tasks.py:8"]),
        (
            "shop.orders.tasks.plain_job",
            ["nothing makes a task", "tasks.py:11"],
        ),
    ] {
        differs(&files, wrong, right, &words);
    }
    for right in [
        "orders.clean",
        "celery.backend_cleanup",
        "acme_jobs.tasks.run",
    ] {
        assert!(with(&files, right).is_empty(), "{right}");
    }
    assert_eq!(
        with(&files, "billing.tasks.pay"),
        ["open: billing.tasks.pay: the task may belong to a program outside this repo"]
    );
}

#[test]
fn a_task_that_the_code_registers_in_another_way_is_left_open() {
    let list = (
        "app/beat.py",
        "S = {'a': {'task': 'app.tasks.send', 'schedule': 60}}\n",
    );
    for tasks in [
        "from .more import *\n",
        "from .more import send\n",
        "from x import wrap\n@wrap\ndef send(): ...\n",
        "def other(): ...\napp.register_task(Other())\n",
        "@app.task(name=PREFIX + 'x')\ndef other(): ...\n",
    ] {
        let found = said(&compared(&[
            ("app/__init__.py", ""),
            list,
            ("app/tasks.py", tasks),
        ]));
        assert!(
            found.len() == 1 && found[0].starts_with("open"),
            "{tasks}: {found:?}"
        );
    }
    let class = "class send(Task): ...\n";
    assert!(said(&compared(&[
        ("app/__init__.py", ""),
        list,
        ("app/tasks.py", class)
    ]))
    .is_empty());
}

#[test]
fn a_task_given_to_the_clock_in_code() {
    let code = "from shop.orders.tasks import send_reports\nfrom shop.orders import tasks\n\
                def setup(sender, **k):\n    sender.add_periodic_task(60, $NAME.s())\n";
    let mut files = vec![TASKS, ("shop/celery.py", code)];
    files.extend(PACKAGES);
    for wrong in ["send_report", "tasks.send_report"] {
        differs(
            &files,
            wrong,
            "send_reports",
            &["no code has the task", "tasks.py:4"],
        );
    }
    assert!(with(&files, "tasks.send_reports").is_empty());
}

#[test]
fn a_job_of_django_crontab_needs_no_task() {
    let list = "CRONJOBS = [('0 3 * * *', '$NAME')]\n";
    let mut files = vec![TASKS, ("shop/settings.py", list)];
    files.extend(PACKAGES);
    let right = "shop.orders.tasks.plain_job";
    differs(
        &files,
        "shop.orders.tasks.plain_jobs",
        right,
        &["tasks.py:11"],
    );
}

/// A workflow that runs by the clock, with one line of script.
const WORKFLOW: &str = "on:\n  schedule:\n    - cron: '0 3 * * *'\njobs:\n  a:\n    steps:\n      \
                        - uses: actions/checkout@v4\n      - run: $NAME\n";

#[test]
fn what_a_step_of_a_workflow_runs() {
    let files = [
        (".github/workflows/a.yml", WORKFLOW),
        ("scripts/clean_up.py", ""),
        ("scripts/clean.sh", ""),
        ("jobs/__init__.py", ""),
        ("jobs/daily.py", ""),
        ("package.json", r#"{"scripts":{"clean:carts":"x"}}"#),
        ("web/package.json", r#"{"scripts":{"build":"x"}}"#),
        ("Makefile", "clean-carts: a\n\techo\n"),
        ("manage.py", ""),
        ("shop/management/commands/send_reports.py", ""),
    ];
    for (wrong, right, words) in [
        (
            "python scripts/cleanup.py",
            "python scripts/clean_up.py",
            "isn't in the repository",
        ),
        (
            "uv run python scripts/clean_ups.py --x",
            "uv run scripts/clean_up.py",
            "clean_up.py:1",
        ),
        (
            "cd scripts && bash cleen.sh",
            "cd scripts && bash clean.sh",
            "isn't in",
        ),
        ("./scripts/clean_up.sh", "./scripts/clean.sh", "isn't in"),
        (
            "A=1 python -m jobs.weekly",
            "A=1 python -m jobs.daily",
            "isn't in",
        ),
        (
            "npm run clean:cart",
            "npm ci && npm run clean:carts",
            "package.json:1",
        ),
        (
            "cd web && npm run clean:carts",
            "cd web && npm run build",
            "no script",
        ),
        ("make clean-cart", "make clean-carts", "Makefile:1"),
        (
            "python manage.py send_report",
            "python manage.py send_reports",
            "send_reports.py:1",
        ),
        (
            "python manage.py send_report",
            "python manage.py migrate --noinput",
            "no command",
        ),
    ] {
        differs(&files, wrong, right, &[words]);
    }
}

#[test]
fn a_step_whose_files_are_not_those_of_the_repository_is_left_open() {
    let files = [(".github/workflows/a.yml", WORKFLOW), ("scripts/a.py", "")];
    for open in [
        "node dist/clean.js",
        "node lib/clean.js",
        "python scripts/b.py || true",
        "python tests/b.py",
        "curl -o scripts/b.py x && python scripts/b.py",
    ] {
        let found = with(&files, open);
        assert!(
            found.len() == 1 && found[0].starts_with("open"),
            "{open}: {found:?}"
        );
    }
    for quiet in [
        "python -m pytest",
        "python \"$FILE\"",
        "python -c 'a.py'",
        "npm test",
        "echo a.py",
    ] {
        let found = with(&files, quiet);
        assert!(
            found.iter().all(|l| l.starts_with("open")),
            "{quiet}: {found:?}"
        );
    }
    let other = WORKFLOW.replace(
        "@v4\n",
        "@v4\n        with:\n          repository: acme/tools\n",
    );
    let found = with(&[(".github/workflows/a.yml", &other)], "python run.py");
    assert!(
        found.len() == 1 && found[0].starts_with("open"),
        "{found:?}"
    );
    // Without a clock it is no schedule.
    let push = WORKFLOW.replace("schedule:\n    - cron: '0 3 * * *'", "push:");
    assert!(with(&[(".github/workflows/a.yml", &push)], "python run.py").is_empty());
}

#[test]
fn a_wrong_letter_is_a_fault_also_where_the_step_may_fail() {
    let files = [
        (".github/workflows/a.yml", WORKFLOW),
        ("scripts/clean.py", ""),
    ];
    for command in [
        "python scripts/NAME || true",
        "python scripts/NAME > out.txt",
        "python scripts/NAME --out a.json",
        "n=$(python scripts/NAME count)",
        "echo \"n=$(python scripts/NAME count)\" >> \"$GITHUB_OUTPUT\"",
    ] {
        let (wrong, right) = (
            command.replace("NAME", "cleen.py"),
            command.replace("NAME", "clean.py"),
        );
        differs(&files, &wrong, &right, &["isn't in", "clean.py:1"]);
    }
    // This one is made by the step, and that one has another name altogether.
    for open in [
        "curl x > scripts/cleen.py && python scripts/cleen.py",
        "python scripts/report.py || true",
        "echo $(python scripts/report.py || true)",
    ] {
        let found = with(&files, open);
        assert!(
            found.len() == 1 && found[0].starts_with("open"),
            "{open}: {found:?}"
        );
    }
}

#[test]
fn a_block_of_script_and_the_folder_of_a_step() {
    let block = "on:\n  schedule:\n  - cron: 0 3 * * *\ndefaults:\n  run:\n    working-directory: tools\njobs:\n  a:\n    \
                 steps:\n    - uses: actions/checkout@v4\n    - name: x\n      run: |\n        set -e\n        \
                 python $NAME \\\n          --all\n    - run: python b.py\n      working-directory: ./more\n";
    let files = [
        (".github/workflows/a.yml", block),
        ("tools/clean.py", ""),
        ("more/b.py", ""),
    ];
    differs(&files, "cleen.py", "clean.py", &["a.yml:14", "isn't in"]);
}

#[test]
fn an_address_that_a_workflow_asks() {
    let route = "export async function POST() { return Response.json({}); }";
    let files = |line: &str| {
        let text = WORKFLOW.replace("$NAME", line);
        compared(&[
            super::NEXT,
            (".github/workflows/a.yml", &text),
            ("app/api/cron/carts/route.ts", route),
            ("app/api/cron/mail/route.ts", route),
        ])
    };
    for (line, words) in [
        (
            "curl -fsS -X POST ${{ secrets.APP_URL }}/api/cron/carts",
            "",
        ),
        ("curl --data '{}' \"$APP_URL/api/cron/carts\"", ""),
        (
            "curl -X POST https://shop.example/api/cron/cart",
            "no route",
        ),
        ("curl \"$APP_URL/api/cron/carts\"", "takes only POST"),
        (
            "curl -X POST \"$APP_URL/v2/jobs\"",
            "nothing shows that the address belongs",
        ),
        // Somebody else's address.
        ("curl https://status.example/v2/jobs", ""),
    ] {
        let found = super::lines(&files(line));
        match words {
            "" => assert!(found.is_empty(), "{line}: {found:?}"),
            words => assert!(
                found.len() == 1 && found[0].contains(words),
                "{line}: {found:?}"
            ),
        }
    }
}

#[test]
fn a_schedule_inside_the_database() {
    let job = "select cron.schedule('a', '0 3 * * *', $$ $NAME $$);";
    let files = [
        ("supabase/migrations/2.sql", job),
        (
            "supabase/migrations/1.sql",
            "create or replace function public.refresh_totals() returns void as $$ $$;",
        ),
        ("supabase/functions/send-mail/index.ts", ""),
    ];
    differs(
        &files,
        "select refresh_total()",
        "select public.refresh_totals()",
        &["1.sql:1"],
    );
    let post = |name: &str| {
        format!(
            "select net.http_post(url := 'https://x.example/functions/v1/{name}', body := '{{}}')"
        )
    };
    differs(
        &files,
        &post("send-mails"),
        &post("send-mail"),
        &["send-mail/index.ts:1"],
    );
    assert!(with(&files, "delete from logs").is_empty());
    let mut stopped = files.to_vec();
    stopped.push(("supabase/migrations/3.sql", "select cron.unschedule('a');"));
    assert!(with(&stopped, "select refresh_total()").is_empty());
    let elsewhere = with(&files[..1], "select refresh_total()");
    assert!(
        elsewhere.len() == 1 && elsewhere[0].starts_with("open"),
        "{elsewhere:?}"
    );
}

#[test]
fn a_worker_with_a_schedule_has_the_function_that_is_called() {
    let files = [
        (
            "wrangler.toml",
            "main = \"src/index.ts\"\n[triggers]\ncrons = [\"0 3 * * *\"]\n",
        ),
        (
            "src/index.ts",
            "export default { async $NAME(event, env) {} };",
        ),
    ];
    differs(
        &files,
        "fetch",
        "scheduled",
        &["wrangler.toml:3", "src/index.ts:1"],
    );
    let found = compared(&[(files[0].0, files[0].1)]);
    assert_eq!(found.starts.not_compared.len(), 1);
    let quiet = compared(&[("wrangler.toml", "main = \"src/index.ts\"\n"), files[1]]);
    assert_eq!(quiet.starts.read, 0);
}

#[test]
fn a_time_that_does_not_exist_or_never_comes() {
    const NO: &str = "the time of the schedule doesn't exist";
    const NEVER: &str = "the time of the schedule never comes";
    for (path, text, wrong, right, words) in [
        (
            "vercel.json",
            r#"{"crons":[{"path":"/a","schedule":"$NAME"}]}"#,
            "0 24 * * *",
            "0 0 * * *",
            NO,
        ),
        (
            "vercel.json",
            r#"{"crons":[{"path":"/a","schedule":"$NAME"}]}"#,
            "0 0 31 4,6 *",
            "0 0 31 4,5 *",
            NEVER,
        ),
        (
            "netlify.toml",
            "[functions.a]\nschedule = \"$NAME\"\n",
            "0 0 30 2 *",
            "@daily",
            NEVER,
        ),
        (
            "wrangler.toml",
            "[triggers]\ncrons = [\"$NAME\"]\n",
            "60 * * * *",
            "*/5 * * * *",
            NO,
        ),
        (
            "k8s/a.yaml",
            "kind: CronJob\nspec:\n  schedule: \"$NAME\"\n",
            "0 0 0 * *",
            "0 0 1 * *",
            NO,
        ),
        (
            "src/a.ts",
            "import cron from 'node-cron';\ncron.schedule('$NAME', run);\n",
            "0 0 32 * *",
            "*/10 * * * * *",
            NO,
        ),
        (
            "src/a.ts",
            "class A { @Cron('$NAME') run() {} }\n",
            "0 0 25 * * *",
            "0 0 23 * * mon-fri",
            NO,
        ),
        (
            "src/a.ts",
            "export const a = inngest.createFunction({ id: 'a' }, { cron: '$NAME' }, run);\n",
            "0 9 * 13 *",
            "TZ=Europe/Paris 0 9 * 12 *",
            NO,
        ),
        (
            "src/a.ts",
            "new CronJob('$NAME', run);\n",
            "0 0 * * 8",
            "0 0 30 1 *",
            NO,
        ),
        (
            "a.py",
            "t = CronTrigger.from_crontab('$NAME')\n",
            "0 0 31 11 *",
            "0 0 29 2 *",
            NEVER,
        ),
        (
            "a.py",
            "CRONJOBS = [('$NAME', 'a.run')]\ndef run(): ...\n",
            "0 24 * * *",
            "0 23 * * *",
            NO,
        ),
        (
            "m/1.sql",
            "select cron.schedule('a', '$NAME', $$ delete from a $$);",
            "0 0 31 9 *",
            "30 seconds",
            NEVER,
        ),
    ] {
        let written: String = wrong.to_string();
        let found = with(&[(path, text)], wrong);
        let of_time = |l: &&String| l.contains(&format!("`{written}`"));
        let line = found
            .iter()
            .find(of_time)
            .unwrap_or_else(|| panic!("{path} {wrong}: {found:?}"));
        assert!(line.contains(words), "{line}");
        let found = with(&[(path, text)], right);
        assert!(
            !found.iter().any(|l| l.contains("the time")),
            "{path} {right}: {found:?}"
        );
    }
}

#[test]
fn the_time_of_a_queue_in_python() {
    for (parts, is_wrong) in [
        ("hour=24", true),
        ("minute='*/5', hour='8-20/4'", false),
        ("0, 0, day_of_month='30', month_of_year='2'", true),
        ("0, 0, day_of_month='31', month_of_year='4,6'", true),
        ("0, 0, day_of_month='29', month_of_year=2", false),
        ("minute=HOW_OFTEN, hour=24", false),
        ("day_of_week='mon,fri'", false),
        ("minute=60", true),
    ] {
        let code = format!("x = {{'task': 'a.b', 'schedule': crontab({parts})}}\n");
        let found = compared(&[("beat.py", &code)]);
        assert_eq!(
            found.starts.wrong_times.len(),
            usize::from(is_wrong),
            "{parts}"
        );
    }
}

#[test]
fn a_comment_and_a_test_are_no_schedule() {
    let found = compared(&[
        (
            "src/a.ts",
            "// cron.schedule('0 24 * * *', run);\nconst cronHelp = { example: '0 24 * * *' };\n",
        ),
        ("src/a.test.ts", "cron.schedule('0 24 * * *', run);\n"),
        (
            "supabase/migrations/1.sql",
            "-- select cron.schedule('a', '0 24 * * *', 'select b()');\n",
        ),
    ]);
    assert_eq!((found.starts.read, found.starts.times), (0, 0));
}

#[test]
fn nothing_is_missing_when_files_were_not_read_unless_a_file_that_was_decides_it() {
    let list = "S = {'a': {'task': 'app.jobs.run', 'schedule': 60}, 'b': {'task': 'app.tasks.sent', 'schedule': 60}}\n";
    let files = [
        ("app/__init__.py", ""),
        ("app/beat.py", list),
        ("app/tasks.py", "@shared_task\ndef send(): ...\n"),
    ];
    let found = super::compared_in(&files, false);
    let wrong: Vec<&str> = found.starts.wrong.iter().map(|w| w.name.as_str()).collect();
    assert_eq!(wrong, ["app.tasks.sent"]);
    assert_eq!(found.starts.wrong[0].thing, Thing::Task);
    assert_eq!(compared(&files).starts.wrong.len(), 2);
}

#[test]
fn a_file_that_was_not_read_leaves_only_a_name_without_a_like_one_open() {
    let of = |command: &str, uses: &str| {
        let text = WORKFLOW.replace("$NAME", command).replace(
            "actions/checkout@v4\n",
            &format!("actions/checkout@v4\n      - uses: {uses}\n"),
        );
        let files = [
            (".github/workflows/a.yml", text.as_str()),
            (".github/actions/set-up/action.yml", ""),
            ("scripts/clean.py", ""),
            ("scripts/step1.py", ""),
        ];
        let found = compared_in(&files, false);
        (found.starts.wrong.len(), found.starts.not_compared.len())
    };
    let right = "./.github/actions/set-up";
    assert_eq!(of("python scripts/clean.py", right), (0, 0));
    assert_eq!(of("python scripts/cleen.py", right), (1, 0));
    assert_eq!(
        of("python scripts/clean.py", "./.github/actions/set-uo"),
        (1, 0)
    );
    // Another name, and the next number of a row.
    assert_eq!(of("python scripts/report.py", right), (0, 1));
    assert_eq!(of("python scripts/step2.py", right), (0, 1));
    assert_eq!(
        of("python scripts/clean.py", "./.github/actions/deploy"),
        (0, 1)
    );
}
