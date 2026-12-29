//! Celery: the name of a task and the values it takes.

use super::{repo, Seen};

const APP: &str = "from celery import Celery\n\napp = Celery(\"shop\")\n";
const TASKS: &str = "from .celery import app\n\n\n@app.task\ndef pay(order_id, amount, note=None):\n    charge(order_id, amount)\n\n\n@app.task(bind=True, name=\"orders.close\")\ndef close(self, order_id):\n    self.retry()\n";

/// A shop whose view starts tasks.
fn shop(tasks: &str, starts: &str) -> Seen {
    let view = format!("from shop.tasks import pay, close\nfrom shop.celery import app\nfrom celery import chain, signature\n\n\ndef view(order, more):\n    {starts}\n");
    repo(&[
        ("src/shop/__init__.py", ""),
        ("src/shop/celery.py", APP),
        ("src/shop/tasks.py", tasks),
        ("src/shop/views.py", &view),
    ])
}

#[track_caller]
fn right(starts: &str) {
    println!("{starts}");
    let seen = shop(TASKS, starts);
    seen.is_right();
    let notes = seen.notes();
    assert!(notes.is_empty(), "{notes:?}");
}

/// The one sentence there is.
#[track_caller]
fn wrong(starts: &str) -> String {
    println!("{starts}");
    let seen = shop(TASKS, starts);
    let lines = seen.found.lines(&seen.lists);
    assert_eq!(seen.differences().len(), 1, "{lines:#?}");
    lines[1].clone()
}

#[test]
fn a_task_gets_the_values_it_takes() {
    for starts in [
        "pay.delay(1, 2)",
        "pay.delay(1, amount=2, note=\"a\")",
        "pay.apply_async((1, 2))",
        "pay.apply_async(args=[1, 2], countdown=3)",
        "pay.apply_async(kwargs={\"order_id\": 1, \"amount\": 2})",
        "values = (1, 2)\n    pay.apply_async(args=values)",
        "values = {\"order_id\": 1}\n    values[\"amount\"] = 2\n    pay.apply_async(kwargs=values)",
        "pay.si(1, 2).delay()",
        // The one before it in a chain gives the first value.
        "chain(pay.s(1, 2), close.s()).delay()",
        "app.send_task(\"shop.tasks.pay\", args=(1, 2))",
        "app.send_task(\"orders.close\", kwargs={\"order_id\": 1})",
        "signature(\"orders.close\", args=(1,)).delay()",
        "app.conf.beat_schedule = {\"a\": {\"task\": \"orders.close\", \"schedule\": 5, \"args\": (1,)}}",
        // Django starts them after the transaction.
        "pay.delay_on_commit(1, 2)",
        "pay.apply_async_on_commit(args=(1,), kwargs={\"amount\": 2})",
        "transaction.on_commit(partial(pay.delay, 1, amount=2))",
        "partial(pay.apply_async, (1, 2))",
        // Nobody sees what these hold, and they may fit.
        "close.delay(*more)",
        "pay.delay(**more)",
        "pay.apply_async(kwargs=more)",
    ] {
        let seen = shop(TASKS, starts);
        println!("{starts}");
        assert_eq!(seen.differences(), Vec::<String>::new());
    }
    right("pay.delay(1, 2)");
    right("close.delay(1)");
}

#[test]
fn a_task_that_fails_with_its_values() {
    for starts in [
        "pay.delay(1)",
        "pay.apply_async((1,))",
        "pay.apply_async(args=[1])",
        "pay.apply_async(kwargs={\"order_id\": 1})",
        "app.send_task(\"shop.tasks.pay\", args=(1,))",
        "values = {\"order_id\": 1}\n    pay.apply_async(kwargs=values)",
        "app.conf.beat_schedule = {\"a\": {\"task\": \"shop.tasks.pay\", \"schedule\": 5, \"args\": (1,)}}",
    ] {
        let line = wrong(starts);
        assert!(line.contains("(`amount`)"), "{line}");
        assert!(line.contains("src/shop/tasks.py:5"), "{line}");
    }
    for starts in ["pay.delay(1, 2, 3, 4)", "close.delay(1, 2)"] {
        let line = wrong(starts);
        assert!(line.contains("fails with so many values"), "{line}");
    }
    for starts in [
        "pay.delay(1, 2, remark=\"a\")",
        "pay.apply_async(args=(1, 2), kwargs={\"remark\": 1})",
    ] {
        let line = wrong(starts);
        assert!(line.contains("`remark` is given"), "{line}");
        assert!(line.contains("takes no value of that name"), "{line}");
    }
    // The name that is given stands for the one that is missing.
    let line = wrong("pay.delay(order=1, amount=2)");
    assert!(line.contains("`order` is given"), "{line}");
}

#[test]
fn a_name_that_no_task_has() {
    for starts in [
        "app.send_task(\"shop.tasks.payy\", args=(1, 2))",
        "app.send_task(\"shop.jobs.pay\", args=(1, 2))",
        "app.conf.beat_schedule = {\"a\": {\"task\": \"order.close\", \"schedule\": 5}}",
    ] {
        println!("{starts}");
        let seen = shop(TASKS, starts);
        assert_eq!(seen.differences().len(), 1);
    }
    // Another program may have it.
    let seen = shop(TASKS, "app.send_task(\"billing.export\")");
    seen.is_not_compared("src/shop/views.py:7", "another package or program");
    // A name that isn't shown, and a task that isn't: one note.
    for starts in ["app.send_task(more)", "more.apply_async()"] {
        let seen = shop(TASKS, starts);
        let notes = seen.notes();
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(notes[0].contains("does not show which one"), "{notes:?}");
    }
}

#[test]
fn what_a_task_takes_is_only_told_when_it_is_shown() {
    let of = |tasks: &str| shop(tasks, "pay.delay(1)").differences().len();
    // A decorator of the app, and a class of the app, may give it more.
    let decorated = "from .celery import app\n\n\ndef locked(run):\n    return lambda one: run(one, 2)\n\n\n@app.task\n@locked\ndef pay(one, two):\n    pass\n";
    assert_eq!(of(decorated), 0);
    let based = "from .celery import app\n\n\nclass Base(app.Task):\n    def __call__(self, *args, **kwargs):\n        kwargs[\"two\"] = 2\n        return super().__call__(*args, **kwargs)\n\n\n@app.task(base=Base)\ndef pay(one, two):\n    pass\n";
    assert_eq!(of(based), 0);
    assert_eq!(of(&based.replace("[\"two\"]", "[\"six\"]")), 1);
    assert_eq!(of("from celery import shared_task\n\n\n@shared_task\ndef pay(*args, **kwargs):\n    pass\n"), 0);
    // `task` of something else is no task of Celery.
    assert_eq!(
        of("from other import app\n\n\n@app.task\ndef pay(one, two):\n    pass\n"),
        0
    );
}

#[test]
fn a_task_is_followed_through_the_files_it_goes_through() {
    let view = "from shop import jobs\nfrom shop.jobs import pay as start\n\n\ndef view():\n    start.delay(1)\n    jobs.pay.delay(1)\n";
    for init in ["from .orders import *\n", "from .orders import pay\n"] {
        let seen = repo(&[
            ("shop/__init__.py", ""),
            ("shop/celery.py", APP),
            ("shop/jobs/__init__.py", init),
            (
                "shop/jobs/orders.py",
                "from ..celery import app\n\n\n@app.task()\ndef pay(one, two):\n    pass\n",
            ),
            ("shop/views.py", view),
        ]);
        println!("{init}");
        assert_eq!(seen.differences().len(), 1);
        let line = &seen.found.lines(&seen.lists)[1];
        assert!(
            line.contains("shop/views.py:6") && line.contains("shop/views.py:7"),
            "{line}"
        );
    }
}

/// A task that nobody starts is right, and other tools for jobs are named as not read.
#[test]
fn what_is_not_read_is_said() {
    let seen = shop(TASKS, "pass");
    assert_eq!(seen.differences(), Vec::<String>::new());
    assert_eq!(seen.notes(), Vec::<String>::new());
    let seen = repo(&[(
        "a.py",
        "import dramatiq\n\n\n@dramatiq.actor\ndef pay():\n    pass\n",
    )]);
    assert_eq!(
        seen.notes(),
        ["messages of this kind are not read: Dramatiq jobs"]
    );
}

/// The end of a sentence is no beginning of a name.
#[test]
fn a_sentence_hides_no_task() {
    let of = |text: &str| {
        let more = format!("def tell(kind):\n    return {text}\n");
        let start = "from .celery import app\n\napp.send_task(\"order.close\")\n";
        let files = [
            ("shop/celery.py", APP),
            ("shop/tasks.py", TASKS),
            ("shop/start.py", start),
            ("shop/words.py", &more),
        ];
        repo(&files).differences().len()
    };
    assert_eq!(of("\"We can't find this order.\""), 1);
    assert_eq!(of("\"order.\" + kind"), 0);
    assert_eq!(of("f\"order.{kind}\""), 0);
}

#[test]
fn a_start_after_the_transaction_is_a_start() {
    for starts in [
        "pay.delay_on_commit(1)",
        "pay.apply_async_on_commit(args=(1,))",
        "transaction.on_commit(partial(pay.delay, 1))",
        "transaction.on_commit(functools.partial(pay.apply_async, kwargs={\"order_id\": 1}))",
        "transaction.on_commit(lambda: pay.delay(1))",
    ] {
        let line = wrong(starts);
        assert!(line.contains("amount"), "{line}");
        assert!(line.contains("src/shop/views.py:7"), "{line}");
    }
}
