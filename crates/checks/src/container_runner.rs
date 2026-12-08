//! The container check runner (#671): client install, build and tests run in a container.
//!
//! Part a (this commit): the pure pieces. [`command`] builds the `run` arguments (no host
//! environment, network only for install), [`policy`] decides which runner a run gets (a client
//! run never gets the host runner) and whether the container tool is ready, [`copy`] makes the
//! copy of the worktree the container runs on, and [`settings`] holds the limits with their
//! defaults until the limits registry (#673) lands.

pub mod command;
pub mod copy;
pub mod policy;
pub mod settings;
