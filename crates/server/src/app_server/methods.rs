//! Which method of an address does the work of a call that uses another one (#1776).

/// How well `there` fits a call with the method `call`, 0 for the best. `None` when it does other
/// work: a call that saves something never means `GET`, and nothing means `DELETE` by mistake.
pub fn fits(call: &str, there: &str) -> Option<usize> {
    let order: &[&str] = match call {
        "PUT" => &["PATCH", "POST"],
        "PATCH" => &["PUT", "POST"],
        "POST" => &["PUT", "PATCH"],
        "GET" | "HEAD" => &["GET", "POST"],
        "DELETE" => &["POST"],
        _ => &[],
    };
    order.iter().position(|method| *method == there)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_that_saves_never_means_a_method_that_reads_or_removes() {
        for call in ["POST", "PUT", "PATCH", "DELETE"] {
            for there in ["GET", "HEAD", "DELETE", "", "*"] {
                assert_eq!(fits(call, there), None, "{call} {there}");
            }
        }
        assert!(fits("PUT", "PATCH") < fits("PUT", "POST"));
        assert!(fits("PATCH", "PUT") < fits("PATCH", "POST"));
        assert!(fits("POST", "PUT") < fits("POST", "PATCH"));
        assert_eq!(fits("GET", "DELETE"), None);
    }
}
