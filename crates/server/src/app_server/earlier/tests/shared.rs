//! Rows with the same words, and names that a file takes out of an object.

use super::*;

fn hidden(mut entry: Entry) -> Entry {
    if let Entry::Call(call) = &mut entry {
        let not_shown = "a helper makes it".to_string();
        call.address = Shown::NotShown { not_shown };
    }
    entry
}

/// The row at another line.
fn row_at(path: &str, line: usize, code: &str) -> Finding {
    Finding {
        path: path.to_string(),
        line,
        snippet: code.to_string(),
        ..row(SAYS)
    }
}

fn lines(rows: &[Finding]) -> Vec<(&str, usize)> {
    rows.iter().map(|f| (f.path.as_str(), f.line)).collect()
}

const API: &str = "src/api.ts";
const OTHER: &str = "src/other.ts";
const NEW: &str = "src/new.ts";

/// Two rows of one problem never take one call while another one is left, whichever comes first. When one
/// call is gone, both stand at the one that is left, and one question is made of them.
#[test]
fn each_row_of_one_problem_has_a_call_of_its_own() {
    let own = || Some(Base::SameOrigin);
    let call = |path: &str, line: usize| entry_in(path, own(), line, "POST", REMIND);
    let anew = "api.post(send);\napi.post(resend);\n";
    let rows = [
        row_at(API, 1, "api.post(a);"),
        row_at(API, 2, "api.post(b);"),
    ];
    let of = |files: &[(&str, &str)], calls: Vec<Entry>| {
        let found = all_placed(&rows, files, Some(&compared(calls)));
        let mut both = found.clone();
        leave_one_of_each(&mut both);
        (
            found.len(),
            lines(&both)
                .iter()
                .map(|(p, l)| (p.to_string(), *l))
                .collect::<Vec<_>>(),
        )
    };
    let is = |places: &[(&str, usize)]| {
        let places = places.iter().map(|(path, line)| (path.to_string(), *line));
        (2, places.collect::<Vec<_>>())
    };
    let file = [(API, anew)];
    let two = of(&file, vec![call(API, 1), call(API, 2)]);
    assert_eq!(two, is(&[(API, 1), (API, 2)]));
    assert_eq!(of(&file, vec![call(API, 1)]), is(&[(API, 1)]));
    // The line that a row quotes is its own, also when the other row comes first and is nearer.
    let first = "api.post(b);\napi.post(send);\n";
    let swapped = of(&[(API, first)], vec![call(API, 1), call(API, 2)]);
    assert_eq!(swapped, is(&[(API, 2), (API, 1)]));
    // One stays and the other one goes to another file.
    let files = [(API, "api.post(b);\n"), (NEW, "api.post(send);\n")];
    let one_went = of(&files, vec![call(API, 1), call(NEW, 1)]);
    assert_eq!(one_went, is(&[(NEW, 1), (API, 1)]));
}

/// One call was not listed or its address isn't shown. Then it can still be there, also when another row
/// with the same words has the only call that the list shows.
#[test]
fn a_call_that_the_list_does_not_show_is_not_the_one_of_another_row() {
    let own = || Some(Base::SameOrigin);
    let call = |path: &str, line: usize| entry_in(path, own(), line, "POST", REMIND);
    let rows = [
        row_at(API, 3, "api.post(a);"),
        row_at(OTHER, 1, "api.post(b);"),
    ];
    let of = |files: &[(&str, &str)], lists: &AppServer| {
        let found = all_placed(&rows, files, Some(lists));
        lines(&found)
            .iter()
            .map(|(p, l)| (p.to_string(), *l))
            .collect::<Vec<_>>()
    };
    let is =
        |places: [(&str, usize); 2]| places.map(|(path, line)| (path.to_string(), line)).to_vec();
    let files = [
        (API, "api.post(address(id));\n"),
        (OTHER, "\napi.post(b);\n"),
    ];
    let lists = compared(vec![hidden(call(API, 1)), call(OTHER, 2)]);
    assert_eq!(of(&files, &lists), is([(API, 3), (OTHER, 2)]));
    // No list of the first file.
    let mut lists = compared(vec![call(OTHER, 2)]);
    assert_eq!(of(&files, &lists), is([(OTHER, 2), (OTHER, 2)]));
    let Some(Saved::Read(list)) = lists.repos.get_mut("acme/app") else {
        unreachable!()
    };
    list.gaps.push(Gap {
        part: "src".to_string(),
        reason: "it was not reviewed".to_string(),
        only_calls: false,
    });
    assert_eq!(of(&files, &lists), is([(API, 3), (OTHER, 2)]));
    // The call went to a new file, and its address isn't shown there.
    let files = [files[1], (NEW, "\n\napi.post(address(id));\n")];
    let lists = compared(vec![hidden(call(NEW, 3)), call(OTHER, 2)]);
    assert_eq!(of(&files, &lists), is([(NEW, 3), (OTHER, 2)]));
}

/// A file that takes the name out of an object reads it. Then no other file is searched for the name.
#[test]
fn a_name_that_its_file_takes_out_of_an_object_is_read_there() {
    let mut f = row_at("src/page.ts", 3, "show(order.due);");
    f.detail = format!(
        "{SAYS}{HEADLINE_SEP}The app calls `GET /api/orders/late` and reads `due` from the answer. The \
         answer of the server in acme/app does not hold it. The call is in `src/api.ts`, line 1."
    );
    let bill = ("src/bill.ts", "sum(b.due);\n");
    let at = |text: &str| {
        let found = placed(&f, &[("src/page.ts", text), bill], None).unwrap();
        (found.path, found.line)
    };
    for (text, line) in [
        ("const { due } = order;\nshow(due);\n", 1),
        ("const { id, due: when } = order;\nshow(when);\n", 1),
        ("const {\n  id,\n  due,\n} = order;\n", 3),
        ("const { customer: { due }, id } = order;\n", 1),
        ("let due;\n({ due } = order);\n", 2),
        ("for (const { due } of orders) show(due);\n", 1),
        ("orders.map(({ due }) => show(due));\n", 1),
        ("orders.map(({ due = 0 }: Order, i) => show(due));\n", 1),
        ("export function Page({ id, due }: Order): Node {\n", 1),
        ("function page({ due }) {\n", 1),
        ("const { due }: Order = order;\n", 1),
        (
            "const { id, due }: { id: number; due: string } = order;\n",
            1,
        ),
        ("const [{ due }] = orders;\n", 1),
        ("const [first, { due }]: Order[] = orders;\n", 1),
        ("[{ due }] = orders;\n", 1),
        ("const { /* the day */ due } = order;\n", 1),
        ("const {\n  id, // of the order\n  due,\n} = order;\n", 3),
        ("const {\n  url = \"https://a.b\",\n  due,\n} = order;\n", 3),
        ("show(order[\"due\"]);\n", 1),
        ("show(order?.['due']);\n", 1),
    ] {
        assert_eq!(at(text), ("src/page.ts".to_string(), line), "{text}");
    }
    for text in [
        "type Order = { due: string };\n",
        "const order: { due: string } = load();\n",
        "const due = 1;\nsend({ due });\n",
        "save({ order: { id, due } });\n",
        "if (send({ due })) {\n}\n",
        "const { overdue } = order;\n",
        "const { late: due } = order;\n",
        "import { due } from \"./due\";\n",
        "const same = { due } == order;\n",
        "const all = [{ due }];\n",
        "const { late = send({ due }, 1) } = order;\n",
        "const { late = { due } } = order;\n",
        "const order = isLate ? { due } : (late = load());\n",
        "const day: { due } = load();\n",
        "send([{ due }]);\nlate = 1;\n",
    ] {
        assert_eq!(at(text), ("src/bill.ts".to_string(), 1), "{text}");
    }
}

/// Two lines read one name. Both go down, or one of them goes to another file.
#[test]
fn each_line_that_reads_a_name_keeps_a_place_of_its_own() {
    let said = format!(
        "{SAYS}{HEADLINE_SEP}The app calls `GET /api/orders/late` and reads `due` from the answer. The \
         answer of the server in acme/app does not hold it. The call is in `src/api.ts`, line 1."
    );
    let rows = [1, 2].map(|line| Finding {
        detail: said.clone(),
        ..row_at("src/page.ts", line, "show(order.due);")
    });
    let line = "show(order.due);\n";
    let page = format!("\n\n\n{line}{line}");
    let found = all_placed(&rows, &[("src/page.ts", &page)], None);
    assert_eq!(lines(&found), [("src/page.ts", 4), ("src/page.ts", 5)]);
    let files = [("src/page.ts", line), (NEW, "\nshow(order.due);\n")];
    let found = all_placed(&rows, &files, None);
    assert_eq!(lines(&found), [("src/page.ts", 1), (NEW, 2)]);
}

/// Another call with the same address was compared and fits. It settles the row only when its own call
/// is that one for sure, or when every call that it can be was compared.
#[test]
fn a_call_settles_only_the_row_that_is_about_it() {
    let own = || Some(Base::SameOrigin);
    let call = |path: &str, line: usize| entry_in(path, own(), line, "POST", REMIND);
    let open = |path: &str| {
        let mut entry = call(path, 1);
        if let Entry::Call(call) = &mut entry {
            let all = false;
            let names = Vec::new();
            call.reads = Shown::Shown(Fields { names, all });
        }
        entry
    };
    let f = row_at(API, 1, "api.post(`/api/orders/${id}/remind`);");
    let settled = |files: &[(&str, &str)], calls: Vec<Entry>, is_whole: bool| {
        let calls = calls.into_iter().chain([entry(None, 1, "POST", REMIND)]);
        let mut lists = compared(calls.collect());
        let Some(Saved::Read(list)) = lists.repos.get_mut("acme/app") else {
            unreachable!()
        };
        list.gaps.extend((!is_whole).then(|| Gap {
            part: "src".to_string(),
            reason: "it was not reviewed".to_string(),
            only_calls: false,
        }));
        let earlier = of_files(files);
        let mut found = place::places(&earlier, vec![f.clone()], Some(&lists));
        let (there, own) = found.pop().unwrap();
        Compared::of(&lists).unwrap().has_settled(&there, own)
    };
    let new = (NEW, "send(1);\n");
    // Its line is still there. No other call and no list says anything of it.
    let same = [(API, f.snippet.as_str()), new];
    for (other, is_whole) in [
        (call(NEW, 1), true),
        (open(NEW), true),
        (hidden(call(NEW, 1)), true),
        (call(NEW, 1), false),
    ] {
        assert!(settled(&same, vec![call(API, 1), other], is_whole));
    }
    // Its line was written anew, so its call can be any of them.
    let anew = [(API, "api.post(`/api/orders/${id}/remind`, {});\n"), new];
    for files in [anew, [(API, "api.post(paths.remind);\n"), new]] {
        assert!(settled(&files, vec![call(API, 1), call(NEW, 1)], true));
        for (other, is_whole) in [
            (open(NEW), true),
            (hidden(call(NEW, 1)), true),
            (call(NEW, 1), false),
        ] {
            assert!(!settled(&files, vec![call(API, 1), other], is_whole));
        }
    }
}

/// Where the row stands now, and whether its place is a guess.
fn place_of(f: &Finding, files: &[(&str, &str)], calls: Vec<Entry>) -> (String, usize, bool) {
    let found = place::places(&of_files(files), vec![f.clone()], Some(&compared(calls))).pop();
    let (there, _) = found.unwrap();
    let is_a_guess = is_a_guess(&there);
    (there.path, there.line, is_a_guess)
}

/// The place of a row is known on its own line in its own file, and at the only call that it can be. In
/// any other case it is a guess, also on a line like its own in another file: a second call can begin with
/// the same words.
#[test]
fn a_place_that_nobody_can_tell_is_a_guess() {
    let own = || Some(Base::SameOrigin);
    let call = |path: &str, line: usize| entry_in(path, own(), line, "POST", REMIND);
    let f = row_at(API, 1, "api.post(`/api/orders/${id}/remind`);");
    let line = f.snippet.as_str();
    let (page, anew) = ("export const page = 1;\n", "api.post(paths.remind);\n");
    let at = |path: &str, is_a_guess: bool| (path.to_string(), 1, is_a_guess);
    let two = || vec![call(NEW, 1), call(OTHER, 1)];
    let stays = place_of(
        &f,
        &[(API, line), (NEW, anew)],
        vec![call(API, 1), call(NEW, 1)],
    );
    assert_eq!(stays, at(API, false));
    let moved = [(API, page), (NEW, anew), (OTHER, line)];
    assert_eq!(place_of(&f, &moved, two()), at(OTHER, true));
    let one = place_of(&f, &[(API, page), (NEW, anew)], vec![call(NEW, 1)]);
    assert_eq!(one, at(NEW, false));

    let both_anew = [(API, page), (NEW, anew), (OTHER, anew)];
    assert_eq!(place_of(&f, &both_anew, two()), at(NEW, true));
    let hidden = || hidden(call(NEW, 1));
    assert_eq!(
        place_of(&f, &[(API, page), (NEW, anew)], vec![hidden()]),
        at(API, true)
    );
    let beside = [(API, anew), (NEW, anew)];
    assert_eq!(
        place_of(&f, &beside, vec![call(API, 1), hidden()]),
        at(API, true)
    );
}

/// The address stands on a line of its own, and two calls begin with the same `await api.post(`. The line
/// doesn't show which of them it is. The first one went away and can't be compared.
#[test]
fn a_quoted_line_without_the_address_makes_no_place_known() {
    let own = || Some(Base::SameOrigin);
    let call = |path: &str, line: usize| entry_in(path, own(), line, "POST", REMIND);
    let begins = "await api.post(";
    let f = row_at(API, 1, begins);
    let text = format!("{begins}\n  `/api/orders/${{id}}/remind`,\n);\n");
    let page = "export const page = 1;\n";
    let calls = |path: &str| vec![call(path, 1), hidden(call(NEW, 1))];
    let at = |path: &str| (path.to_string(), 1, true);
    let away = [(API, page), (OTHER, text.as_str()), (NEW, "send(1);\n")];
    assert_eq!(place_of(&f, &away, calls(OTHER)), at(OTHER));
    let beside = [(API, text.as_str()), (NEW, "send(1);\n")];
    assert_eq!(place_of(&f, &beside, calls(API)), at(API));
    // The only call with the address is the one.
    let (_, _, is_a_guess) = place_of(&f, &beside, vec![call(API, 1)]);
    assert!(!is_a_guess);
}

/// Two rows quoted one line, word for word, at two places of a file, and only one such line is left. It
/// is known of neither that it is its own.
#[test]
fn a_line_that_two_rows_quoted_is_known_of_neither_when_one_is_left() {
    let own = || Some(Base::SameOrigin);
    let call = |path: &str, line: usize| entry_in(path, own(), line, "POST", REMIND);
    let line = "api.post(`/api/orders/${id}/remind`, {";
    let mut other = row_at(API, 5, line);
    other.detail += " It asks for more.";
    let rows = [row_at(API, 1, line), other];
    let of = |text: &str, calls: Vec<Entry>| {
        let calls = calls.into_iter().chain([entry(None, 1, "POST", REMIND)]);
        let lists = compared(calls.collect());
        let files = [(API, text), (NEW, "send(1);\n")];
        let found = place::places(&of_files(&files), rows.to_vec(), Some(&lists));
        let now = Compared::of(&lists).unwrap();
        let found = found.iter();
        found
            .map(|(f, own)| (f.line, is_a_guess(f), now.has_settled(f, *own)))
            .collect::<Vec<_>>()
    };
    let both = format!("{line}\n\n\n\n{line}\n");
    let two = vec![call(API, 1), call(API, 5), hidden(call(NEW, 1))];
    assert_eq!(of(&both, two), [(1, false, true), (5, false, true)]);
    let one = vec![call(API, 1), hidden(call(NEW, 1))];
    assert_eq!(
        of(&format!("{line}\n"), one),
        [(1, true, false), (1, true, false)]
    );
    // Every call that they can be was compared, so nobody has to know which one it is.
    let settled = of(&format!("{line}\n"), vec![call(API, 1)]);
    assert!(settled.iter().all(|(_, _, settled)| *settled));
}

/// The links to other rows and the lines that a row names change without the difference.
#[test]
fn two_rows_say_the_same_when_only_a_line_or_a_link_differs() {
    let of = |said: &str| {
        let mut f = row(SAYS);
        f.detail = format!("{SAYS}{HEADLINE_SEP}{said}");
        f
    };
    let link =
        "See also \"A title\" in acme/app (`src/a.ts`, line 4): the two may be about the same.";
    let own = of("It reads `due`. The server (`src/server.js`, line 3) does not send it.");
    let same = of(&format!(
        "It reads `due`. The server (`src/server.js`, line 12) does not send it. {link}"
    ));
    let other = of("It reads `total`. The server (`src/server.js`, line 3) does not send it.");
    assert!(say_the_same(&own, &same) && say_the_same(&as_question(own.clone()), &same));
    assert!(!say_the_same(&own, &other));
}

/// A guess stays one, whatever the next rescans read: also when a call stands on its line and when the
/// changed files have none. A question that was saved before places were noted counts as a guess.
#[test]
fn nothing_but_a_full_inspection_settles_a_guess() {
    let call = entry_in(API, Some(Base::SameOrigin), 1, "POST", REMIND);
    let line = "api.post(`/api/orders/${id}/remind`);";
    let mut guess = as_question(row_at(API, 1, line));
    assert!(!is_a_guess(&guess));
    mark_as_a_guess(&mut guess);
    assert_eq!(as_question(guess.clone()), guess);
    let mut of_before = guess.clone();
    of_before.captures.remove(PLACE_CAPTURE);
    let settled = |f: &Finding, files: &[(&str, &str)], calls: Vec<Entry>| {
        let lists = compared(
            calls
                .into_iter()
                .chain([entry(None, 1, "POST", REMIND)])
                .collect(),
        );
        let earlier = of_files(files);
        let (there, own) = place::places(&earlier, vec![f.clone()], Some(&lists))
            .pop()
            .unwrap();
        assert_eq!(is_a_guess(&there), is_a_guess(f));
        let now = Compared::of(&lists).unwrap();
        // The same when its own file didn't change.
        let (_, stayed) = place::stayed(&earlier, f.clone(), Some(&lists));
        now.has_settled(&there, own) || now.has_settled(f, stayed)
    };
    let known = as_question(row_at(API, 1, line));
    assert!(settled(&known, &[(API, line)], vec![call.clone()]));
    for f in [&guess, &of_before] {
        assert!(!settled(f, &[(API, line)], vec![call.clone()]));
        assert!(!settled(f, &[(API, "export const page = 1;\n")], vec![]));
    }
}

/// Two rows at one place become one, and a question goes when the rescan has a row of its own there. What
/// is left keeps the note.
#[test]
fn the_note_of_a_guess_is_not_lost_with_its_row() {
    let known = as_question(row(SAYS));
    let mut guess = known.clone();
    mark_as_a_guess(&mut guess);
    let mut rows = vec![known.clone(), guess.clone()];
    leave_one_of_each(&mut rows);
    assert_eq!(rows, [guess.clone()]);
    for (asked, is_guess) in [(&known, false), (&guess, true)] {
        let mut found = [row(SAYS)];
        assert!(is_found_again(asked, &mut found));
        assert_eq!(is_a_guess(&found[0]), is_guess);
    }
}
