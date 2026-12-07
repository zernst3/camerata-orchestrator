//! The blockchain labels of the detected stack (#856 story 1): a repo whose manifest names a
//! blockchain client library is a "Blockchain client", shown with the library ("Blockchain client
//! (ethers)"); a Rust program built on `anchor-lang` is an "Anchor program". The server's stack
//! detection sets the labels and sends the libraries (`RepoStack::chain_libraries`); the stack row
//! and Coverage name them through [`framework_display`], so both say the same.

/// The framework label for app-side code that talks to a blockchain through a client library.
pub const BLOCKCHAIN_CLIENT: &str = "Blockchain client";

/// The framework label for an on-chain Solana program written with the Anchor framework.
pub const ANCHOR_PROGRAM: &str = "Anchor program";

/// A framework label as the stack row and Coverage show it: [`BLOCKCHAIN_CLIENT`] with the
/// libraries that set it ("Blockchain client (ethers, viem)"), every other label as it is.
pub fn framework_display(framework: &str, chain_libraries: &[String]) -> String {
    if framework == BLOCKCHAIN_CLIENT && !chain_libraries.is_empty() {
        format!("{framework} ({})", chain_libraries.join(", "))
    } else {
        framework.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blockchain_client_is_shown_with_its_libraries() {
        assert_eq!(
            framework_display(BLOCKCHAIN_CLIENT, &["ethers".to_string()]),
            "Blockchain client (ethers)"
        );
        assert_eq!(
            framework_display(
                BLOCKCHAIN_CLIENT,
                &["ethers".to_string(), "viem".to_string()]
            ),
            "Blockchain client (ethers, viem)"
        );
        assert_eq!(
            framework_display(BLOCKCHAIN_CLIENT, &[]),
            "Blockchain client"
        );
    }

    #[test]
    fn every_other_label_is_shown_as_it_is() {
        assert_eq!(framework_display("React", &["ethers".to_string()]), "React");
        assert_eq!(
            framework_display(ANCHOR_PROGRAM, &["ethers".to_string()]),
            "Anchor program"
        );
    }
}
