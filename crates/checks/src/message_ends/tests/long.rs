//! Long expressions and long lists. The work grows evenly with them, counted in steps and not in
//! seconds.

use super::repo;
use crate::ends_shared::steps::at_most_evenly;

#[test]
fn a_long_chain_in_python() {
    at_most_evenly(200, |links| {
        let chain = ".x(1)".repeat(links);
        let found = repo(&[
            (
                "app.py",
                "import socketio\nsio = socketio.AsyncServer()\nsio.emit(\"paid\", 1)\n",
            ),
            (
                "report.py",
                &format!("def report(db):\n    return db{chain}\n"),
            ),
        ]);
        assert_eq!(found.lists.ends.len(), 1);
    });
}

#[test]
fn a_long_list_of_names_in_python() {
    at_most_evenly(200, |parts| {
        let sum: String = (0..parts).map(|i| format!(" + a{i} + \"x{i}\"")).collect();
        let found = repo(&[(
            "app.py",
            &format!(
                "import socketio\nsio = socketio.AsyncServer()\nsio.emit(\"paid\", 1)\nlong = 1{sum}\n"
            ),
        )]);
        assert_eq!(found.lists.ends.len(), 1);
    });
}

#[test]
fn a_text_put_together_from_many_parts_in_typescript() {
    at_most_evenly(400, |parts| {
        let sum: String = (0..parts).map(|i| format!(" + \"x{i}\"")).collect();
        let found = repo(&[(
            "app.ts",
            &format!(
                "import {{ Server }} from \"socket.io\";\nconst io = new Server();\nio.emit(\"paid\", 1);\nexport const long = \"\"{sum};\n"
            ),
        )]);
        assert_eq!(found.lists.ends.len(), 1);
    });
}

#[test]
fn one_constant_in_many_parts_of_a_text_in_typescript() {
    at_most_evenly(400, |parts| {
        let sum = " + PAID".repeat(parts);
        let found = repo(&[(
            "app.ts",
            &format!(
                "import {{ Server }} from \"socket.io\";\nconst io = new Server();\nconst PAID = \"paid\";\nio.emit(PAID, 1);\nexport const long = \"\"{sum};\n"
            ),
        )]);
        assert_eq!(found.lists.ends.len(), 1);
    });
}
