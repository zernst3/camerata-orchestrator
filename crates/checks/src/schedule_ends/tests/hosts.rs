//! Schedules in the files of hosts: what their command runs.

use super::compared;

const MANAGE: (&str, &str) = ("backend/manage.py", "import django");
const COMMAND: (&str, &str) = (
    "backend/shop/management/commands/send_mails.py",
    "class Command: ...",
);
const CLEAN: (&str, &str) = ("scripts/clean_carts.py", "print(1)");

const RENDER: &str = "services:\n  - type: web\n    name: shop\n    startCommand: python scripts/serve.py\n  - type: cron\n    name: mails\n    schedule: \"0 3 * * *\"\n    rootDir: backend\n    startCommand: python manage.py send_mails\n  - type: cron\n    name: carts\n    schedule: \"0 4 * * *\"\n    dockerCommand: python /app/scripts/clean_carts.py\n";
const KUBE: &str = "apiVersion: apps/v1\nkind: Deployment\nspec:\n  containers:\n    - command: [\"python\", \"scripts/serve.py\"]\n---\napiVersion: batch/v1\nkind: CronJob\nspec:\n  schedule: \"0 3 * * *\"\n  jobTemplate:\n    spec:\n      containers:\n        - name: mails\n          command: [\"python\", \"manage.py\"]\n          args: [\"send_mails\"]\n        - name: carts\n          command:\n            - python\n            - /app/scripts/clean_carts.py\n            - --all\n";
const APP: &str = "{\n  \"cron\": [\n    { \"command\": \"python backend/manage.py send_mails\", \"schedule\": \"@daily\" },\n    { \"command\": \"python scripts/clean_carts.py\", \"schedule\": \"0 4 * * *\" }\n  ]\n}\n";
const RAILWAY: &str = "[deploy]\nstartCommand = \"python backend/manage.py send_mails && python scripts/clean_carts.py\"\ncronSchedule = \"0 3 * * *\"\n";

const FILES: [(&str, &str); 4] = [
    ("render.yaml", RENDER),
    ("deploy/cron.yaml", KUBE),
    ("app.json", APP),
    ("railway.toml", RAILWAY),
];

/// Things that are started, and the names of the wrong ones with their line.
fn of(path: &str, text: &str) -> (usize, usize, Vec<String>) {
    let found = compared(&[MANAGE, COMMAND, CLEAN, (path, text)]).starts;
    let wrong = found
        .wrong
        .iter()
        .map(|w| format!("{}:{}", w.name, w.at.line));
    (found.read, found.not_compared.len(), wrong.collect())
}

#[test]
fn a_right_command_is_found() {
    for (path, text) in FILES {
        assert_eq!(of(path, text), (2, 0, vec![]), "{path}");
    }
}

#[test]
fn a_wrong_name_is_certain_where_it_stands() {
    for ((path, text), (mail, clean)) in FILES.into_iter().zip([(9, 13), (15, 18), (3, 4), (2, 2)])
    {
        let wrong = text
            .replace("send_mails", "send_mials")
            .replace("clean_carts", "clean_cart");
        let (read, open, wrong) = of(path, &wrong);
        assert_eq!((read, open), (2, 0), "{path}");
        assert!(
            wrong[0].starts_with("send_mials:") && wrong[0].ends_with(&format!(":{mail}")),
            "{path}: {wrong:?}"
        );
        assert!(
            wrong[1].ends_with(&format!("clean_cart.py:{clean}")),
            "{path}: {wrong:?}"
        );
    }
}

#[test]
fn what_no_clock_starts_is_not_read() {
    for (path, text) in [
        (
            "render.yaml",
            "services:\n  - type: worker\n    startCommand: python scripts/clean_cart.py\n",
        ),
        (
            "deploy/a.yaml",
            "kind: Job\nspec:\n  command: [\"python\", \"scripts/clean_cart.py\"]\n",
        ),
        (
            "app.json",
            "{\"scripts\": {\"postdeploy\": \"python scripts/clean_cart.py\"}}",
        ),
        (
            "railway.toml",
            "[deploy]\nstartCommand = \"python scripts/clean_cart.py\"\n",
        ),
    ] {
        assert_eq!(of(path, text), (0, 0, vec![]), "{path}");
    }
}
