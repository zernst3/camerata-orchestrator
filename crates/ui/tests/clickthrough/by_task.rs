//! #936: the one review table's By Task view and Task column, clicked through in a real browser.
//! A zero-token inspection lands on its results; the Queue shows a Task column, the By Task
//! button groups the rows under the Tasks the server draws (the client package's own), each
//! header with its title (the ticket's), highest severity and row count, and a second press
//! switches back.

use super::support::{self, Stack};

/// The Task headers on screen, in order, as `title|severity|count|no-task`.
fn task_headers(stack: &Stack) -> Vec<String> {
    let json = stack.js_string(
        "JSON.stringify([...document.querySelectorAll('.queue-split-table .queue-hdr-task')].map(e => \
         [e.querySelector('.queue-hdr-label').textContent.trim(), \
          e.querySelector('.queue-hdr-severity').textContent.trim(), \
          e.querySelector('.queue-hdr-count').textContent.trim(), \
          e.classList.contains('queue-hdr-no-task') ? 'no-task' : ''].join('|')))",
    );
    serde_json::from_str(&json).expect("the headers")
}

/// Choose an Order of the Queue by its key, as a person picking it in the Order select.
fn choose_order(stack: &Stack, key: &str) {
    stack.js(&format!(
        "(() => {{ const s = document.querySelector('.queue-order-select'); s.value = '{key}'; \
         s.dispatchEvent(new Event('change', {{ bubbles: true }})); return s.value; }})()"
    ));
}

/// "Critical" for "critical".
fn label(severity: &str) -> String {
    let mut c = severity.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

fn rows_label(n: usize) -> String {
    if n == 1 {
        "1 row".to_string()
    } else {
        format!("{n} rows")
    }
}

#[test]
fn by_task_groups_the_queue_under_the_servers_tasks_and_switches_back() {
    let stack = super::queue_headers::open_queue();
    stack.wait_for("a rule header", "T.count('.queue-hdr-rule') > 0");

    // The default view carries a read-only Task column.
    stack.wait_for(
        "the Task column",
        "T.all('.queue-split-table th').some(e => e.textContent.trim() === 'Task')",
    );

    // The Tasks the server draws for this inspection, by the client package's rules.
    let view = support::get_json(&format!("{}/review/tasks", stack.api));
    let tasks = view["tasks"].as_array().cloned().unwrap_or_default();
    assert!(
        !tasks.is_empty(),
        "anti-vacuity: the seed has Tasks: {view}"
    );
    let rows_of = |t: usize| tasks[t]["rows"].as_array().map_or(0, Vec::len);

    // The Task cells read the Task's title, never the column's sort value ("000001 ..."). The
    // curated cut opens with its rule groups closed, so the cells are read in the flat cut
    // ("Critical first"), where every row is on screen, and the curated cut is then restored.
    choose_order(&stack, "critical_first");
    stack.wait_for(
        "the rows of the flat cut",
        "T.count('.queue-split-table .queue-hdr-rule') === 0 && T.count('.queue-split-table td') > 0",
    );
    let cells: Vec<String> = serde_json::from_str(&stack.js_string(
        "JSON.stringify([...document.querySelectorAll('.queue-split-table .queue-task-cell')].map(e => e.textContent.trim()))",
    ))
    .expect("the Task cells");
    let titles: Vec<&str> = tasks.iter().filter_map(|t| t["title"].as_str()).collect();
    assert!(
        cells.iter().any(|c| titles.contains(&c.as_str())),
        "some Task cell reads a server Task's title: {cells:?} {titles:?}"
    );
    assert!(
        cells.iter().all(|c| {
            let digits = c.chars().take_while(char::is_ascii_digit).count();
            !(digits == 6 && c[6..].starts_with(' '))
        }),
        "no Task cell shows the sort value: {cells:?}"
    );
    choose_order(&stack, "curated");
    stack.wait_for("the rule headers", "T.count('.queue-hdr-rule') > 0");

    // By Task: one header for each Task with a row here, in the server's order.
    stack.click(".queue-by-task", "By Task");
    stack.wait_for(
        "the Task headers",
        "T.count('.queue-split-table .queue-hdr-task') > 0",
    );
    assert!(stack.js_bool(
        "document.querySelector('.queue-by-task').getAttribute('aria-pressed') === 'true'"
    ));
    // The Queue reads the Tasks of the inspection its rows are, named by the id the scan answer
    // carries (`inspection_id`), so a newer inspection of the same run never answers for them.
    let reads: Vec<String> = stack
        .requests()
        .into_iter()
        .filter(|r| r.path().ends_with("/review/tasks"))
        .map(|r| r.target)
        .collect();
    assert!(!reads.is_empty(), "anti-vacuity: the app read the Tasks");
    assert!(
        reads.iter().all(|t| t.contains("inspection=insp-")),
        "every Tasks read names its inspection: {reads:?}"
    );
    assert!(
        stack.js_bool("T.count('.queue-split-table .queue-hdr-rule') === 0"),
        "no rule header and no group action under By Task"
    );
    let headers = task_headers(&stack);
    // Each Task header names a server Task, in the server's order, with its title and severity.
    // Its count is this table's rows of the Task (the Unresolved tab), so at most the server's:
    // the Task's rows already decided sit in the other tabs.
    let mut next = 0;
    let mut shown = 0;
    for (i, h) in headers.iter().enumerate() {
        let parts: Vec<&str> = h.split('|').collect();
        assert_eq!(parts.len(), 4, "{h}");
        let count: usize = parts[2]
            .split_whitespace()
            .next()
            .and_then(|n| n.parse().ok())
            .unwrap_or_else(|| panic!("a count: {h}"));
        assert_eq!(parts[2], rows_label(count), "{h}");
        shown += count;
        if parts[3] == "no-task" {
            assert_eq!(
                i,
                headers.len() - 1,
                "the No Task group is last: {headers:?}"
            );
            assert_eq!(parts[0], "No Task", "{h}");
            continue;
        }
        let t = (next..tasks.len())
            .find(|t| {
                tasks[*t]["title"].as_str() == Some(parts[0])
                    && label(tasks[*t]["severity"].as_str().unwrap_or_default()) == parts[1]
            })
            .unwrap_or_else(|| panic!("{h} is not a server Task after {next}: {tasks:?}"));
        assert!(
            count <= rows_of(t),
            "{h}: the server has {} rows",
            rows_of(t)
        );
        next = t + 1;
    }
    let unresolved: usize = stack
        .js_string(
            "([...document.querySelectorAll('.triage-tab')].find(e => e.textContent.trim().startsWith('Unresolved')) || {textContent: ''}).textContent.replace(/[^0-9]/g, '')",
        )
        .parse()
        .expect("the Unresolved count");
    assert_eq!(
        shown, unresolved,
        "every row of the table is under one header: {headers:?}"
    );
    // The Task titles read as the tickets do: never a bare sub-group label.
    assert!(
        headers.iter().all(|h| !h.starts_with("All|")),
        "{headers:?}"
    );
    // Every header is read-only.
    assert!(stack.js_bool("T.count('.queue-split-table .queue-hdr-task button') === 0"));

    // And back: a second press returns the rule groups.
    stack.click(".queue-by-task", "By Task");
    stack.wait_for(
        "the rule headers back",
        "T.count('.queue-split-table .queue-hdr-rule') > 0 && T.count('.queue-split-table .queue-hdr-task') === 0",
    );
    assert!(stack.js_bool(
        "document.querySelector('.queue-by-task').getAttribute('aria-pressed') === 'false'"
    ));
    stack.assert_no_model_calls();
}
