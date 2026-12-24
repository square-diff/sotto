Rust 1.58, edition 2021 (so no `let ... else`, no inline `{x.y}`), with the crates `serde` (derive), `serde_json` and `http_client`. Program: `src/NN.rs`, your own tests in it with `#[test]`. Everything is built with `--release`.

http_client: `http_client::send(method: &str, url: &str, headers: &[(&str, &str)], body: &str) -> Result<Response, String>` with `Response { status: u16, headers: Vec<(String, String)>, body: String }` and `response.header(name) -> Option<&str>`. Any status is `Ok`. Redirects of GET are followed.
