//! BUILD.md, "Before a release": what cannot be reached is no fault. This needs no made-up house, only a port of this
//! computer that is closed.
mod common;
use c4_ctx::json;
use common::Bench;

/// The internet does not answer the speed test: said as that, of the quiet kind (a warning in the log), and no result
/// of 0 Mb/s is kept.
#[tokio::test]
async fn an_internet_that_does_not_answer_is_no_fault() {
    let b = Bench::new("reach");
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let e = b.run("speed_test", json!({ "to": "internet", "server": format!("http://127.0.0.1:{port}"), "seconds": 3 })).await.unwrap_err();
    assert_eq!((e.status, e.code.as_str(), e.only_reach()), (502, "no_internet", true), "{e:?}");
    assert!(e.message.starts_with("The internet did not answer."), "{e:?}");
    assert_eq!(b.ok("speeds", json!({})).await["results"].as_array().map(Vec::len), Some(0));
}
