//! What a crash may say outside the program. The text of a panic can quote what the code was
//! working on (a slice error prints the string it cut), so it can hold a client's code or a key.
//! Only a text written in the program itself is shown; any other is left out and said to be.

use std::any::Any;

/// Said in place of a panic text that was put together while the program ran.
pub const LEFT_OUT: &str =
    "its message is left out, because it can quote a file that was being read";

/// The text of a caught panic when it is a literal of the program, else [`LEFT_OUT`].
///
/// A panic carries a `&'static str` only when its text has nothing filled in; everything else is a
/// `String`.
pub fn of_payload(payload: &(dyn Any + Send)) -> &'static str {
    payload
        .downcast_ref::<&'static str>()
        .copied()
        .unwrap_or(LEFT_OUT)
}

/// Why a task did not finish. Use this and never the error itself: a `JoinError` prints the text of
/// the panic behind it.
pub fn of_join(e: &tokio::task::JoinError) -> String {
    if e.is_cancelled() {
        "it was cancelled".to_string()
    } else {
        format!("it crashed; {LEFT_OUT}")
    }
}

/// Make a crash say where it happened on the console and nothing it was working on. The standard
/// text would print the panic's own message, which lands in a terminal or a log file.
pub fn keep_off_the_console() {
    std::panic::set_hook(Box::new(|info| {
        let at = info.location().map_or_else(
            || "an unknown place".to_string(),
            |l| format!("{}:{}", l.file(), l.line()),
        );
        eprintln!("crashed at {at}: {}", of_payload(info.payload()));
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A slice error quotes the text it cut: the crash the app would meet on a client's file.
    fn cut_a_client_line() {
        let line = format!("const plan = 'planted-{}-é';", "client-value");
        let at = line.find('é').unwrap() + 1;
        assert!(line[..at].is_empty());
    }

    fn quotes_the_line(text: &str) -> bool {
        text.contains("planted-client-value")
    }

    #[test]
    fn a_text_made_at_run_time_is_left_out_and_a_text_of_the_program_is_kept() {
        let caught = std::panic::catch_unwind(cut_a_client_line).unwrap_err();
        let whole = caught.downcast_ref::<String>().unwrap();
        assert!(quotes_the_line(whole), "anti-vacuity: {whole}");
        assert_eq!(of_payload(caught.as_ref()), LEFT_OUT);
        let caught = std::panic::catch_unwind(|| panic!("the lock was poisoned")).unwrap_err();
        assert_eq!(of_payload(caught.as_ref()), "the lock was poisoned");
    }

    /// The scan's own job, its git reads and its secret search, each crashed on a client's line.
    #[tokio::test]
    async fn no_failure_text_of_a_scan_quotes_the_line_it_crashed_on() {
        let jobs = crate::jobs::JobStore::new();
        let id = jobs.create("audit", None);
        crate::routes::run_job_body_with_panic_guard(&jobs, &id, async {
            cut_a_client_line();
        })
        .await;
        let job = jobs.get(&id).unwrap().message.unwrap();

        let read = crate::client_source::git::blocking_until_dropped(|_| cut_a_client_line())
            .await
            .unwrap_err();

        let joined = tokio::task::spawn_blocking(|| {
            cut_a_client_line();
            Default::default()
        })
        .await;
        let (_, _, search) = crate::onboard::secret_only::settle_join(joined, 0);

        for text in [job, read, search.unwrap()] {
            assert!(!quotes_the_line(&text), "{text}");
            assert!(text.contains(LEFT_OUT), "{text}");
        }
    }
}
