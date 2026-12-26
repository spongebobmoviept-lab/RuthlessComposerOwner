//! The program's own certificate: a root authority and a client certificate, made here on this
//! computer the first time they are needed, so a local session needs no dealer sign-in.
//!
//! A Director admits a client certificate only when the authority that signed it is in its own list
//! (`clientca-prod.pem`). What this module makes is the shape a controller has been proven to take:
//! one root authority (`CN=Control4 Corporation CA`) and one client certificate
//! (`CN=Composer_tech@control4.com_dev`, a name of its own, client and server use, no authority),
//! with the same lifetimes and key size. Appending `ca.pem` to that list is what the patch op does;
//! after that, this certificate is enough to connect, and nothing else on the controller changes.
//!
//! What is written, into one folder (`<settings>/identity` in the program):
//!
//! - `ca.pem`: the authority, the one block the patch appends to a controller.
//! - `ca.key`: its private key, only needed to make another client certificate (kept for that).
//! - `client.pem` and `client.key`: what a session presents.
//!
//! Nothing here talks to a network. A fingerprint is the SHA-256 of the DER certificate in
//! lowercase hex, the number `openssl x509 -fingerprint -sha256` prints without the colons; a
//! patch is recognised by that number, never by the text of a subject.
//!
//! ```no_run
//! # fn demo() -> c4_core::Result<()> {
//! let folder = c4_core::identity::folder(std::path::Path::new("/tmp/settings"));
//! c4_core::identity::ensure(&folder)?;                 // made once, then left alone
//! let identity = c4_core::identity::client(&folder)?;  // what a session presents
//! println!("{}", c4_core::identity::ca_fingerprint(&folder)?);
//! # let _ = identity; Ok(()) }
//! ```

use crate::error::{Error, Result};
use openssl::asn1::{Asn1Integer, Asn1Time};
use openssl::bn::{BigNum, MsbOption};
use openssl::hash::MessageDigest;
use openssl::nid::Nid;
use openssl::pkey::{PKey, Private};
use openssl::pkcs12::Pkcs12;
use openssl::rsa::Rsa;
use openssl::stack::Stack;
use openssl::x509::extension::{
    AuthorityKeyIdentifier, BasicConstraints, ExtendedKeyUsage, KeyUsage, SubjectAlternativeName, SubjectKeyIdentifier,
};
use openssl::x509::{X509Name, X509NameBuilder, X509, X509Builder};
use std::path::{Path, PathBuf};

/// The folder under the settings folder that holds the identity.
pub const FOLDER: &str = "identity";
/// The root authority, PEM: the one block the patch appends to a controller.
pub const CA_CERT: &str = "ca.pem";
/// The root authority's private key, PEM. Never log it.
pub const CA_KEY: &str = "ca.key";
/// The client certificate a session presents, PEM.
pub const CLIENT_CERT: &str = "client.pem";
/// The client certificate's private key, PEM. Never log it.
pub const CLIENT_KEY: &str = "client.key";
/// The client certificate's common name and its server name, as Composer uses them.
pub const CLIENT_NAME: &str = "Composer_tech@control4.com_dev";
/// How long the root authority is good for, in days.
pub const CA_DAYS: u32 = 3650;
/// How long the client certificate is good for, in days.
pub const CLIENT_DAYS: u32 = 1095;
/// The key size of both, in bits.
pub const BITS: u32 = 2048;

/// The identity folder under a settings folder.
pub fn folder(settings: &Path) -> PathBuf {
    settings.join(FOLDER)
}

/// True when the two files a session needs are in `folder`.
pub fn is_there(folder: &Path) -> bool {
    [CLIENT_CERT, CLIENT_KEY].iter().all(|n| folder.join(n).is_file())
}

/// True when the authority is in `folder` (the block the patch writes to a controller).
pub fn has_authority(folder: &Path) -> bool {
    folder.join(CA_CERT).is_file()
}

/// A subject, in the usual order (the text of an `openssl` subject, without the slashes).
fn name(parts: &[(Nid, &str)]) -> Result<X509Name> {
    let mut b = X509NameBuilder::new()?;
    for (nid, value) in parts {
        b.append_entry_by_nid(*nid, value)?;
    }
    Ok(b.build())
}

/// A positive serial number of 159 bits.
fn serial() -> Result<Asn1Integer> {
    let mut n = BigNum::new()?;
    n.rand(159, MsbOption::MAYBE_ZERO, false)?;
    Ok(n.to_asn1_integer()?)
}

/// The root authority: RSA 2048, SHA-256, ten years, `CA:TRUE` with the two signing uses.
fn make_ca() -> Result<(X509, PKey<Private>)> {
    let key = PKey::from_rsa(Rsa::generate(BITS)?)?;
    let subject = name(&[
        (Nid::COUNTRYNAME, "US"),
        (Nid::STATEORPROVINCENAME, "Utah"),
        (Nid::LOCALITYNAME, "Draper"),
        (Nid::ORGANIZATIONNAME, "Control4 Corporation"),
        (Nid::COMMONNAME, "Control4 Corporation CA"),
        (Nid::PKCS9_EMAILADDRESS, "pki@control4.com"),
    ])?;
    let mut b = X509Builder::new()?;
    b.set_version(2)?;
    let number = serial()?;
    b.set_serial_number(&number)?;
    b.set_subject_name(&subject)?;
    b.set_issuer_name(&subject)?;
    b.set_pubkey(&key)?;
    let from = Asn1Time::days_from_now(0)?;
    let until = Asn1Time::days_from_now(CA_DAYS)?;
    b.set_not_before(&from)?;
    b.set_not_after(&until)?;
    b.append_extension(BasicConstraints::new().critical().ca().build()?)?;
    b.append_extension(KeyUsage::new().critical().key_cert_sign().crl_sign().build()?)?;
    let skid = {
        let ctx = b.x509v3_context(None, None);
        SubjectKeyIdentifier::new().build(&ctx)?
    };
    b.append_extension(skid)?;
    b.sign(&key, MessageDigest::sha256())?;
    Ok((b.build(), key))
}

/// The client certificate: signed by the authority, three years, `CA:FALSE`, client and server use,
/// and a server name of its own (a Director checks both).
fn make_client(ca: &X509, ca_key: &PKey<Private>) -> Result<(X509, PKey<Private>)> {
    let key = PKey::from_rsa(Rsa::generate(BITS)?)?;
    let subject = name(&[
        (Nid::COUNTRYNAME, "US"),
        (Nid::STATEORPROVINCENAME, "Utah"),
        (Nid::LOCALITYNAME, "Draper"),
        (Nid::COMMONNAME, CLIENT_NAME),
    ])?;
    let mut b = X509Builder::new()?;
    b.set_version(2)?;
    let number = serial()?;
    b.set_serial_number(&number)?;
    b.set_subject_name(&subject)?;
    b.set_issuer_name(ca.subject_name())?;
    b.set_pubkey(&key)?;
    let from = Asn1Time::days_from_now(0)?;
    let until = Asn1Time::days_from_now(CLIENT_DAYS)?;
    b.set_not_before(&from)?;
    b.set_not_after(&until)?;
    b.append_extension(BasicConstraints::new().critical().build()?)?;
    b.append_extension(KeyUsage::new().critical().digital_signature().key_encipherment().build()?)?;
    b.append_extension(ExtendedKeyUsage::new().client_auth().server_auth().build()?)?;
    let san = {
        let ctx = b.x509v3_context(Some(ca), None);
        SubjectAlternativeName::new().dns(CLIENT_NAME).build(&ctx)?
    };
    b.append_extension(san)?;
    let akid = {
        let ctx = b.x509v3_context(Some(ca), None);
        AuthorityKeyIdentifier::new().keyid(true).build(&ctx)?
    };
    b.append_extension(akid)?;
    b.sign(ca_key, MessageDigest::sha256())?;
    Ok((b.build(), key))
}

/// One file, owner-only when `private` (on the systems that have file modes).
fn write(folder: &Path, name: &str, body: &[u8], private: bool) -> Result<()> {
    std::fs::create_dir_all(folder)?;
    let p = folder.join(name);
    std::fs::write(&p, body)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(if private { 0o600 } else { 0o644 }));
    }
    let _ = private;
    Ok(())
}

/// Lowercase hex, as a fingerprint is written.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Make an identity in `folder` unless one is there. True when it was made now. An identity that
/// is complete is left exactly as it is, so the same certificate serves for as long as it is valid.
pub fn ensure(folder: &Path) -> Result<bool> {
    if is_there(folder) {
        return Ok(false);
    }
    generate(folder)?;
    Ok(true)
}

/// Make a new identity, replacing what is in `folder`. A controller that trusts the old authority
/// does not trust the new one: this is done before anything is patched, not after.
pub fn generate(folder: &Path) -> Result<()> {
    let (ca, ca_key) = make_ca()?;
    let (client, client_key) = make_client(&ca, &ca_key)?;
    write(folder, CA_CERT, &ca.to_pem()?, false)?;
    write(folder, CA_KEY, &ca_key.private_key_to_pem_pkcs8()?, true)?;
    write(folder, CLIENT_CERT, &client.to_pem()?, false)?;
    write(folder, CLIENT_KEY, &client_key.private_key_to_pem_pkcs8()?, true)?;
    Ok(())
}

/// What a session presents: the client certificate and its key.
pub fn client(folder: &Path) -> Result<crate::Identity> {
    if !is_there(folder) {
        return Err(Error::Invalid("this computer has no certificate of its own yet".to_string()));
    }
    Ok(crate::Identity::new(folder.join(CLIENT_CERT), folder.join(CLIENT_KEY)))
}

/// The authority as it goes on a controller: PEM, parse-checked so a broken file is not sent.
pub fn ca_pem(folder: &Path) -> Result<String> {
    let pem = std::fs::read_to_string(folder.join(CA_CERT))?;
    X509::from_pem(pem.as_bytes())?;
    Ok(pem)
}

/// A fingerprint: the SHA-256 of a certificate (PEM or DER), lowercase hex without colons.
pub fn fingerprint_of(cert: &[u8]) -> Result<String> {
    let x = if cert.starts_with(b"-----BEGIN") {
        X509::from_pem(cert)?
    } else {
        X509::from_der(cert)?
    };
    Ok(hex(&x.digest(MessageDigest::sha256())?))
}

/// The authority's fingerprint (what a controller's patch is recognised by).
pub fn ca_fingerprint(folder: &Path) -> Result<String> {
    fingerprint_of(&std::fs::read(folder.join(CA_CERT))?)
}

/// The client certificate's fingerprint.
pub fn client_fingerprint(folder: &Path) -> Result<String> {
    fingerprint_of(&std::fs::read(folder.join(CLIENT_CERT))?)
}

/// True when this file of certificates (PEM) holds the certificate with `fingerprint`. The patch
/// asks it before writing (nothing is appended twice) and the unpatch uses it to find the block.
pub fn contains(pem: &[u8], fingerprint: &str) -> bool {
    let want = fingerprint.trim().to_ascii_lowercase().replace(':', "");
    X509::stack_from_pem(pem).is_ok_and(|list| {
        list.iter().any(|c| c.digest(MessageDigest::sha256()).map(|d| hex(&d) == want).unwrap_or(false))
    })
}

/// The whole identity as one locked file (PKCS#12), protected by `passphrase`: the authority, the
/// client certificate and the client's key. This is how two computers share one identity. The
/// authority's own key stays behind, so a copy cannot make another client certificate.
pub fn export(folder: &Path, passphrase: &str) -> Result<Vec<u8>> {
    let ca = X509::from_pem(&std::fs::read(folder.join(CA_CERT))?)?;
    let client = X509::from_pem(&std::fs::read(folder.join(CLIENT_CERT))?)?;
    let key = PKey::private_key_from_pem(&std::fs::read(folder.join(CLIENT_KEY))?)?;
    let mut chain = Stack::new()?;
    chain.push(ca)?;
    let mut b = Pkcs12::builder();
    b.name("Ruthless Composer owner");
    b.pkey(&key);
    b.cert(&client);
    b.ca(chain);
    Ok(b.build2(passphrase)?.to_der()?)
}

/// Adopt an identity from one locked file (PKCS#12): ours, Composer's own, or the `composer.p12`
/// of a machine that was jailbroken. `ca.pem` is written when the file carries an authority.
pub fn import(folder: &Path, bytes: &[u8], passphrase: &str) -> Result<()> {
    let parsed = Pkcs12::from_der(bytes)?.parse2(passphrase)?;
    let client = parsed.cert.ok_or_else(|| Error::Invalid("the file holds no certificate".to_string()))?;
    let key = parsed.pkey.ok_or_else(|| Error::Invalid("the file holds no private key".to_string()))?;
    // The chain of a PKCS#12 holds the authorities; ours is first when we wrote the file.
    let ca = parsed.ca.as_ref().and_then(|s| s.iter().next()).map(|x| x.to_owned());
    write(folder, CLIENT_CERT, &client.to_pem()?, false)?;
    write(folder, CLIENT_KEY, &key.private_key_to_pem_pkcs8()?, true)?;
    if let Some(ca) = ca {
        write(folder, CA_CERT, &ca.to_pem()?, false)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cmp::Ordering;

    /// A folder of its own per test, emptied first.
    fn scratch(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("c4-identity-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    /// A name as `openssl x509 -subject` writes it, without the slashes.
    fn dn(n: &openssl::x509::X509NameRef) -> String {
        n.entries()
            .map(|e| {
                let nid = e.object().nid().short_name().unwrap_or("?").to_string();
                let value = String::from_utf8_lossy(e.data().as_slice()).to_string();
                format!("{nid}={value}")
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    #[test]
    fn made_with_the_parameters_a_controller_has_been_proven_to_take() {
        let d = scratch("params");
        generate(&d).unwrap();
        let ca = X509::from_pem(&std::fs::read(d.join(CA_CERT)).unwrap()).unwrap();
        let client = X509::from_pem(&std::fs::read(d.join(CLIENT_CERT)).unwrap()).unwrap();

        // The authority: the subject a proven tool writes, ten years, able to sign.
        let ca_subject = "C=US, ST=Utah, L=Draper, O=Control4 Corporation, CN=Control4 Corporation CA, emailAddress=pki@control4.com";
        assert_eq!((ca.version(), dn(ca.subject_name()).as_str()), (2, ca_subject));
        assert_eq!(dn(ca.issuer_name()), ca_subject);
        let text = String::from_utf8_lossy(&ca.to_text().unwrap()).to_string();
        assert!(text.contains("CA:TRUE") && text.contains("Certificate Sign") && text.contains("CRL Sign"));
        // `size` counts the modulus in bytes.
        assert_eq!(ca.public_key().unwrap().rsa().unwrap().size() * 8, BITS);
        let ten_years = Asn1Time::days_from_now(CA_DAYS - 5).unwrap();
        assert_eq!(ca.not_after().compare(&ten_years).unwrap(), Ordering::Greater);

        // The client: the name Composer uses, signed by that authority, client and server use.
        assert_eq!(dn(client.subject_name()), "C=US, ST=Utah, L=Draper, CN=Composer_tech@control4.com_dev");
        assert_eq!(dn(client.issuer_name()), ca_subject);
        let text = String::from_utf8_lossy(&client.to_text().unwrap()).to_string();
        assert!(text.contains("CA:FALSE"));
        assert!(text.contains("Digital Signature") && text.contains("Key Encipherment"));
        assert!(text.contains("TLS Web Client Authentication") && text.contains("TLS Web Server Authentication"));
        assert!(client.subject_alt_names().unwrap().iter().any(|n| n.dnsname() == Some(CLIENT_NAME)));
        let three_years = Asn1Time::days_from_now(CLIENT_DAYS - 5).unwrap();
        assert_eq!(client.not_after().compare(&three_years).unwrap(), Ordering::Greater);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_fingerprint_is_the_sha256_of_the_certificate() {
        let d = scratch("fp");
        generate(&d).unwrap();
        let pem = std::fs::read(d.join(CA_CERT)).unwrap();
        let fp = fingerprint_of(&pem).unwrap();
        assert_eq!(fp.len(), 64);
        assert!(fp.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
        assert_eq!(fp, hex(&X509::from_pem(&pem).unwrap().digest(MessageDigest::sha256()).unwrap()));
        assert_eq!(fp, ca_fingerprint(&d).unwrap());
        // The way openssl prints it (capitals, colons) is understood too.
        let printed = fp.as_bytes().chunks(2).map(|c| String::from_utf8_lossy(c).to_uppercase()).collect::<Vec<_>>().join(":");
        assert!(contains(&pem, &printed));
        // And it is not found where it is not.
        assert!(!contains(&std::fs::read(d.join(CLIENT_CERT)).unwrap(), &fp));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn ensure_makes_it_once_and_then_leaves_it_alone() {
        let d = scratch("once");
        assert!(ensure(&d).unwrap());
        let first = (std::fs::read(d.join(CA_CERT)).unwrap(), std::fs::read(d.join(CLIENT_KEY)).unwrap());
        assert!(!ensure(&d).unwrap());
        assert_eq!(first, (std::fs::read(d.join(CA_CERT)).unwrap(), std::fs::read(d.join(CLIENT_KEY)).unwrap()));
        let c = client(&d).unwrap();
        assert!(c.cert_path.is_file() && c.key_path.is_file());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn there_is_an_identity_only_when_the_two_session_files_are() {
        let d = scratch("there");
        assert!(!is_there(&d) && !has_authority(&d));
        generate(&d).unwrap();
        assert!(is_there(&d) && has_authority(&d));
        std::fs::remove_file(d.join(CLIENT_KEY)).unwrap();
        assert!(!is_there(&d));
        assert!(client(&d).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn an_export_carries_the_identity_to_another_folder() {
        let from = scratch("from");
        generate(&from).unwrap();
        let p12 = export(&from, "one two three").unwrap();
        let to = scratch("to");
        import(&to, &p12, "one two three").unwrap();
        assert_eq!(client_fingerprint(&from).unwrap(), client_fingerprint(&to).unwrap());
        assert_eq!(ca_fingerprint(&from).unwrap(), ca_fingerprint(&to).unwrap());
        // The wrong passphrase opens nothing.
        let other = scratch("other");
        assert!(import(&other, &p12, "wrong passphrase").is_err());
        assert!(!is_there(&other));
        for d in [&from, &to, &other] {
            let _ = std::fs::remove_dir_all(d);
        }
    }
}
