//! Make (or show) this program's own certificate in a folder, to try the way in by hand.
//!
//! ```text
//! cargo run -p c4-core --example identity -- C:\some\folder
//! ```
//!
//! The folder is made when it is not there; an identity that is already complete is left alone.
//! Nothing is sent anywhere, and nothing is changed on any controller by this.

use std::path::PathBuf;

fn main() -> c4_core::Result<()> {
    let folder = std::env::args()
        .nth(1)
        .map_or_else(|| c4_core::identity::folder(&std::env::temp_dir().join("composer-owner")), PathBuf::from);
    let made = c4_core::identity::ensure(&folder)?;
    println!("folder: {}", folder.display());
    println!("made now: {made}");
    println!("ca fingerprint: {}", c4_core::identity::ca_fingerprint(&folder)?);
    println!("client fingerprint: {}", c4_core::identity::client_fingerprint(&folder)?);
    Ok(())
}
