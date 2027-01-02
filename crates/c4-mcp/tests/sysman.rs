//! The System Manager line of a controller, against a stand-in on this computer. No controller.
//! #20: the tool asked the port of the Director, waited ten seconds, and called the nothing it got an answer.

#[path = "../../c4-core/tests/common/tlskit.rs"]
#[allow(dead_code)]
mod tlskit;

use c4_ctx::c4_core::Identity;
use c4_ctx::{Ctx, CtxConfig, Target};
use c4_mcp::{Options, Server};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Listens there and gives `answer` to a line, then closes. The number is where it listens.
async fn stand_in(at: &str, tls: std::sync::Arc<openssl::ssl::SslContext>, answer: &'static str) -> std::io::Result<u16> {
    let door = tokio::net::TcpListener::bind(at).await?;
    let port = door.local_addr()?.port();
    tokio::spawn(async move {
        while let Ok((tcp, _)) = door.accept().await {
            let mut s = tokio_openssl::SslStream::new(openssl::ssl::Ssl::new(&tls).unwrap(), tcp).unwrap();
            if std::pin::Pin::new(&mut s).accept().await.is_err() { continue }
            let mut line = [0u8; 64];
            let n = s.read(&mut line).await.unwrap_or(0);
            assert_eq!(&line[..n], b"status\n");
            let _ = s.write_all(answer.as_bytes()).await;
            let _ = s.shutdown().await;
        }
    });
    Ok(port)
}

#[tokio::test(flavor = "multi_thread")]
async fn no_answer_is_an_error_and_the_line_is_asked_where_the_system_manager_is() {
    let files = tlskit::Files::new("mcp-sysman");
    let (cert, key) = tlskit::make_cert("test-client", None, false);
    let identity = Identity::new(files.write("c.pem", &cert.to_pem().unwrap()), files.write("k.pem", &key.private_key_to_pem_pkcs8().unwrap()));
    let (cert, key) = tlskit::make_cert("stand-in", None, false);
    let tls = std::sync::Arc::new(tlskit::server_ctx(&cert, &key, true));
    let dir = tempfile::tempdir().unwrap();
    let server = |host: &str| Server::new(Ctx::new(CtxConfig { target: Some(Target { host: host.into(), port: 5021, identity: identity.clone() }), data_dir: dir.path().to_path_buf(), ..Default::default() }), Options::default());

    let silent = stand_in("127.0.0.1:0", tls.clone(), "").await.unwrap();
    let e = server("127.0.0.1").call_tool("sysman", json!({ "port": silent })).await.unwrap_err().message;
    assert!(e.contains("System Manager") && e.contains(&silent.to_string()), "{e}");
    let speaks = stand_in("127.0.0.1:0", tls.clone(), "NAME STATE\ndirector enabled\nOK\n").await.unwrap();
    assert!(server("127.0.0.1").call_tool("sysman", json!({ "port": speaks })).await.unwrap().contains("director enabled"));

    // Without a port: an address of this computer that nobody else uses, where the real port is free. Linux only has those.
    // The process number is in them, so that two runs at the same time do not meet.
    if cfg!(target_os = "linux") {
        let pid = std::process::id();
        let own = |n: u8| format!("127.{n}.{}.{}", pid >> 8 & 255, pid & 255);
        stand_in(&format!("{}:5810", own(58)), tls.clone(), "NAME STATE\ndirector enabled\nOK\n").await.unwrap();
        assert!(server(&own(58)).call_tool("sysman", json!({})).await.unwrap().contains("director enabled"));
        stand_in(&format!("{}:5810", own(59)), tls, "").await.unwrap();
        let e = server(&own(59)).call_tool("sysman", json!({})).await.unwrap_err().message;
        assert!(e.contains("No answer from the System Manager"), "{e}");
    }
}
