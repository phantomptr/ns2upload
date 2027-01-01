//! What NS2Upload does with a Switch 2: transfers, backups, putting them back. The command line (ns2-cli) and
//! the engine with its page (ns2-engine) are two faces of this.
pub mod backup;
pub mod client;
pub mod find;
pub mod names;
#[rustfmt::skip]
#[allow(dead_code)]
mod ns2_gen;
mod push;
pub mod restore;
#[cfg(any(test, feature = "stand-in"))]
pub mod stand_in;
pub mod told;
pub mod transfer;
pub mod versions;

pub type Res<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;
