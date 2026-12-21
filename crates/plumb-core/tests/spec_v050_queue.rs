//! Acceptance tests for calls that a client sends together while the model loads (v0.5.0,
//! docs/ARCHITECTURE.md, plumb-core "Loading").

use plumb_core::{LoadingTools, Session};
use plumb_mcp::{Content, ToolHandler};
use serde_json::json;
use std::sync::mpsc;
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_millis(1500);

fn small() -> Session {
    let (text, _) = plumb_gen::generate(&plumb_gen::GenOptions {
        storeys: 1,
        bays_x: 1,
        bays_y: 1,
        ..plumb_gen::GenOptions::default()
    });
    Session::from_bytes(text.as_bytes()).expect("the generated building opens")
}

/// The text of a `query` call, whether it is an error, and how long it took.
fn query(tools: &mut LoadingTools) -> (String, bool, Duration) {
    let start = Instant::now();
    let reply = tools.call("query", json!({}));
    let took = start.elapsed();
    match &reply.content[0] {
        Content::Text(text) => (text.clone(), reply.is_error, took),
        other => panic!("{other:?}"),
    }
}

#[test]
fn calls_sent_together_do_not_wait_one_after_the_other() {
    let (go, gate) = mpsc::channel::<()>();
    let mut tools = LoadingTools::start("big.rvt", move || {
        let _ = gate.recv();
        Ok(small())
    })
    .with_wait(WAIT);
    let (text, is_error, took) = query(&mut tools);
    assert!(is_error && text.contains("is still loading"), "{text}");
    assert!(took >= WAIT, "{took:?}");
    // Three more calls that were in the pipe already.
    for _ in 0..3 {
        let (text, is_error, took) = query(&mut tools);
        assert!(is_error && text.contains("is still loading"), "{text}");
        assert!(took < Duration::from_millis(400), "{took:?}");
    }
    // A call that comes later is a new question, and waits.
    std::thread::sleep(Duration::from_millis(1100));
    let (_, is_error, took) = query(&mut tools);
    assert!(is_error);
    assert!(took >= WAIT, "{took:?}");
    // When the model is there, a call is answered, also right after one that gave up.
    go.send(()).expect("the loader waits");
    std::thread::sleep(Duration::from_millis(600));
    let (text, is_error, _) = query(&mut tools);
    assert!(!is_error, "{text}");
}

#[test]
fn a_model_that_becomes_ready_during_a_wait_answers_that_call() {
    let mut tools = LoadingTools::start("m.ifc", || {
        std::thread::sleep(Duration::from_millis(300));
        Ok(small())
    })
    .with_wait(Duration::from_secs(20));
    let (text, is_error, took) = query(&mut tools);
    assert!(!is_error, "{text}");
    assert!(took < Duration::from_secs(10), "{took:?}");
}
