//! Connect to a Director with the program's own certificate, the owner-mode way in.
//!
//! ```text
//! cargo run -p c4-core --example connect -- 192.0.2.10 C:\some\folder
//! ```
//!
//! It prints the Director's name when the controller takes the certificate, and the TLS error when
//! it does not (the certificate's authority is not in the controller's list yet: the patch adds it).

use std::path::PathBuf;

#[tokio::main(flavor = "current_thread")]
async fn main() -> c4_core::Result<()> {
    let mut words = std::env::args().skip(1);
    let host = words.next().unwrap_or_else(|| "127.0.0.1".to_string());
    let folder = words
        .next()
        .map_or_else(|| c4_core::identity::folder(&std::env::temp_dir().join("composer-owner")), PathBuf::from);
    let identity = c4_core::identity::client(&folder)?;
    match c4_core::Director::connect(&host, c4_core::DIRECTOR_PORT, &identity).await {
        Ok(director) => {
            let info = director.director_info().await?;
            let said = c4_core::decode::director_info(&info.root);
            println!("connected to {host}: {} ({}), item {}", said.name, said.uuid, said.dev_id);
            Ok(())
        }
        Err(e) => {
            println!("refused: {e}");
            Err(e)
        }
    }
}
