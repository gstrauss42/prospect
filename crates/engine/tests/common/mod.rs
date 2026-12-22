//! What the end-to-end tests share: a mock upstream server (tests/mock/server.py) for each test and
//! a run's context. No network beyond localhost, no cost.
//!
//! Each test starts its own mock on a port the system picks, so failure injection in one test never
//! leaks into another, and tests can run side by side with anything else.

#![allow(dead_code)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use engine::Ctx;
use model::Progress;
use serde_json::{Value, json};

pub const TODAY: &str = "2026-11-26";

pub struct Mock {
    child: Child,
    port: u16,
    /// Kept open: the mock may still write to it.
    _out: BufReader<ChildStdout>,
}

impl Mock {
    pub fn start() -> Mock {
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/mock/server.py");
        let mut child = Command::new("python3")
            .args([script, "--port", "0"])
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("start the mock server (python3)");
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        out.read_line(&mut line).expect("the mock says where it is");
        let port = line.trim().rsplit(':').next().and_then(|p| p.parse().ok());
        let mock = Mock {
            port: port.unwrap_or_else(|| panic!("no port in {line:?}")),
            child,
            _out: out,
        };
        let deadline = Instant::now() + Duration::from_secs(15);
        while Instant::now() < deadline {
            if mock
                .try_http("GET", "/_health", "")
                .is_some_and(|b| b.contains("true"))
            {
                return mock;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("the mock server didn't come up on port {}", mock.port);
    }

    pub fn base(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    pub fn try_http(&self, method: &str, path: &str, body: &str) -> Option<String> {
        let mut s = TcpStream::connect(("127.0.0.1", self.port)).ok()?;
        s.set_read_timeout(Some(Duration::from_secs(10))).ok()?;
        let req = format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        s.write_all(req.as_bytes()).ok()?;
        let mut out = String::new();
        s.read_to_string(&mut out).ok()?;
        out.split_once("\r\n\r\n").map(|(_, b)| b.to_string())
    }

    pub fn fail(&self, prefix: &str, status: u16, times: u32) {
        let body = json!({ "prefix": prefix, "status": status, "times": times }).to_string();
        self.try_http("POST", "/_fail", &body)
            .expect("inject a failure");
    }

    /// The next `times` chat requests of one stage fail.
    pub fn fail_stage(&self, stage: &str, status: u16, times: u32) {
        self.fail_holding("", stage, status, times);
    }

    /// The same, but only requests with this text in them.
    pub fn fail_holding(&self, text: &str, stage: &str, status: u16, times: u32) {
        let body = json!({
            "prefix": "/v1/chat", "stage": stage, "holds": text, "status": status, "times": times,
        });
        self.try_http("POST", "/_fail", &body.to_string())
            .expect("inject a failure");
    }

    /// Forget every request and injected failure.
    pub fn reset(&self) {
        self.try_http("POST", "/_reset", "{}").expect("reset");
    }

    /// Every request the mock saw: [{method, path, stage, body}].
    pub fn log(&self) -> Vec<Value> {
        let body = self
            .try_http("GET", "/_log", "")
            .expect("read the mock log");
        serde_json::from_str::<Value>(&body)
            .ok()
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
    }

    pub fn client(&self, max_retries: u32) -> deepseek::Client {
        let mut cfg = deepseek::Config::new("mock-key");
        cfg.base_url = self.base();
        cfg.retry_base = Duration::from_millis(5);
        cfg.max_retries = max_retries;
        cfg.chat_timeout = Duration::from_secs(30);
        cfg.tool_timeout = Duration::from_secs(15);
        deepseek::Client::new(cfg)
    }
}

impl Drop for Mock {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub fn entries<'a>(log: &'a [Value], path: &str) -> Vec<&'a Value> {
    log.iter().filter(|e| e["path"] == path).collect()
}

pub fn search_queries(log: &[Value]) -> Vec<String> {
    entries(log, "/v1/tools/search")
        .iter()
        .filter_map(|e| serde_json::from_str::<Value>(e["body"].as_str().unwrap_or("")).ok())
        .filter_map(|b| b["query"].as_str().map(str::to_string))
        .collect()
}

pub fn fetched_urls(log: &[Value]) -> Vec<String> {
    entries(log, "/v1/tools/fetch")
        .iter()
        .filter_map(|e| serde_json::from_str::<Value>(e["body"].as_str().unwrap_or("")).ok())
        .filter_map(|b| b["url"].as_str().map(str::to_string))
        .collect()
}

pub fn chat_stages(log: &[Value]) -> Vec<String> {
    entries(log, "/v1/chat/completions")
        .iter()
        .map(|e| e["stage"].as_str().unwrap_or("").to_string())
        .collect()
}

pub struct Run<T> {
    pub result: T,
    pub progress: Vec<Progress>,
    pub usage: deepseek::Usage,
}

/// `cancel_at`: the stage, or the start of the message, at which the run is stopped.
pub fn with_ctx<T>(
    client: &deepseek::Client,
    cancel_at: Option<&str>,
    f: impl FnOnce(&Ctx) -> T,
) -> Run<T> {
    let log: Mutex<Vec<Progress>> = Mutex::new(Vec::new());
    let cancel = AtomicBool::new(false);
    let cancel_stage = cancel_at.map(str::to_string);
    let progress = |p: Progress| {
        if (cancel_stage.as_deref()).is_some_and(|c| p.stage == c || p.message.starts_with(c)) {
            cancel.store(true, Ordering::Relaxed);
        }
        log.lock().unwrap().push(p);
    };
    let ctx = Ctx {
        ai: client,
        progress: &progress,
        today: TODAY.into(),
        localization: Some("102.65.1.2".into()),
        cancel: &cancel,
    };
    let result = f(&ctx);
    Run {
        result,
        progress: log.into_inner().unwrap(),
        usage: client.usage(),
    }
}

pub fn assert_progress_is_a_good_feed(progress: &[Progress]) {
    assert!(!progress.is_empty());
    assert!(
        progress.windows(2).all(|w| w[0].percent <= w[1].percent),
        "percent must only rise: {progress:?}"
    );
    assert!(
        progress.iter().all(|p| !p.message.trim().is_empty()
            && p.message.chars().count() <= 120
            && !p.message.contains('!')),
        "{progress:?}"
    );
}
