use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};
use tempfile::tempdir;

fn cli_bin() -> &'static str {
    env!("CARGO_BIN_EXE_see4spec")
}

// @spec CLI-CHECK-01
#[test]
fn strict_check_fails_on_dangling_spec_tags() {
    let dir = tempdir().unwrap();
    let arch = dir.path().join("arch");
    let src = dir.path().join("src");
    fs::create_dir_all(&arch).unwrap();
    fs::create_dir_all(&src).unwrap();

    fs::write(
        arch.join("index.yaml"),
        r#"
version: "1"
project:
  id: e2e
  name: E2E Test
source:
  roots:
    - ../src
nodes:
  - id: svc
    kind: container
    name: Service
"#,
    )
    .unwrap();
    fs::write(
        src.join("lib.rs"),
        "// @spec UNKNOWN-99\n#[test]\nfn bad_link() {}\n",
    )
    .unwrap();

    let out = Command::new(cli_bin())
        .current_dir(dir.path())
        .args(["check", "--strict", "--check-traces"])
        .output()
        .unwrap();

    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("T001"));
    assert!(stderr.contains("UNKNOWN-99"));
    assert!(stderr.contains("lib.rs:1"));
    assert!(stderr.contains("bad_link"));
}

// @spec FLOW-BUILD-01
#[test]
fn end_to_end_build_emits_standalone_html_and_embed_js() {
    let dir = tempdir().unwrap();
    let out_dir = dir.path().join("dist");

    let init_out = Command::new(cli_bin())
        .current_dir(dir.path())
        .args(["init", "--dir", "arch"])
        .output()
        .unwrap();
    assert!(init_out.status.success(), "{:?}", init_out);

    let build_out = Command::new(cli_bin())
        .current_dir(dir.path())
        .args(["build", "--entry", "arch/index.yaml", "--out"])
        .arg(&out_dir)
        .output()
        .unwrap();
    assert!(
        build_out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&build_out.stderr)
    );

    let html = fs::read_to_string(out_dir.join("index.html")).unwrap();
    let embed = fs::read_to_string(out_dir.join("embed.js")).unwrap();
    assert!(html.contains("<arch-viewer></arch-viewer>"));
    assert!(html.contains("API-HEALTH-01"));
    assert!(embed.contains("export const GRAPH_DATA"));
}

#[test]
fn cli_diff_and_mcp_subcommands_work_end_to_end() {
    let dir = tempdir().unwrap();
    let base_dir = dir.path().join("base");
    let head_dir = dir.path().join("head");
    let diff_out = dir.path().join("diff-out");
    fs::create_dir_all(&base_dir).unwrap();
    fs::create_dir_all(&head_dir).unwrap();

    fs::write(
        base_dir.join("index.yaml"),
        "version: '1'\nproject:\n  id: d\n  name: D\nnodes:\n  - id: a\n    kind: container\n    name: A\n",
    )
    .unwrap();
    fs::write(
        head_dir.join("index.yaml"),
        "version: '1'\nproject:\n  id: d\n  name: D\nnodes:\n  - id: a\n    kind: container\n    name: A\n    summary: Updated\n  - id: b\n    kind: container\n    name: B\n",
    )
    .unwrap();

    let md_out = Command::new(cli_bin())
        .args([
            "diff",
            base_dir.to_str().unwrap(),
            head_dir.to_str().unwrap(),
            "--format",
            "md",
        ])
        .output()
        .unwrap();
    assert!(md_out.status.success());
    let md_txt = String::from_utf8_lossy(&md_out.stdout);
    assert!(md_txt.contains("+ ADDED"));
    assert!(md_txt.contains("~ MODIFIED"));

    let html_out = Command::new(cli_bin())
        .args([
            "diff",
            base_dir.to_str().unwrap(),
            head_dir.to_str().unwrap(),
            "--format",
            "html",
            "--out",
            diff_out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(html_out.status.success());
    let diff_html = fs::read_to_string(diff_out.join("index.html")).unwrap();
    assert!(diff_html.contains("\"added\":1"));

    // Test `see4spec mcp` stdio handshake
    let mut child = Command::new(cli_bin())
        .args(["mcp", "--entry", head_dir.join("index.yaml").to_str().unwrap()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(stdin, r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{}}}}"#).unwrap();
        writeln!(stdin, r#"{{"jsonrpc":"2.0","id":2,"method":"tools/list"}}"#).unwrap();
    }
    let mcp_out = child.wait_with_output().unwrap();
    assert!(mcp_out.status.success());
    let stdout = String::from_utf8_lossy(&mcp_out.stdout);
    assert!(stdout.contains("list_nodes"));
    assert!(stdout.contains("validate_arch"));
}

#[test]
fn cli_lsp_and_layout_override_build_work_end_to_end() {
    let dir = tempdir().unwrap();
    let out_dir = dir.path().join("dist");

    let init_out = Command::new(cli_bin())
        .current_dir(dir.path())
        .args(["init", "--dir", "arch"])
        .output()
        .unwrap();
    assert!(init_out.status.success());

    // 1. Verify `see4spec build --layout <file> --emit-json` pins node coordinates
    let layout_file = dir.path().join("arch").join(".arch-layout.json");
    fs::write(
        &layout_file,
        r#"{
  "v": 1,
  "scopes": {
    "root": {
      "nodes": {
        "user": { "x": 88, "y": 296 }
      }
    }
  }
}"#,
    )
    .unwrap();

    let build_out = Command::new(cli_bin())
        .current_dir(dir.path())
        .args([
            "build",
            "--entry",
            "arch/index.yaml",
            "--layout",
            layout_file.to_str().unwrap(),
            "--emit-json",
            "--out",
        ])
        .arg(&out_dir)
        .output()
        .unwrap();
    assert!(
        build_out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&build_out.stderr)
    );
    let graph_json = fs::read_to_string(out_dir.join("graph.json")).unwrap();
    assert!(graph_json.contains("\"x\":88.0") || graph_json.contains("\"x\": 88"));
    assert!(graph_json.contains("\"y\":296.0") || graph_json.contains("\"y\": 296"));

    // 2. Verify `see4spec lsp` handles Content-Length framed LSP lifecycle over stdio
    let mut child = Command::new(cli_bin())
        .current_dir(dir.path())
        .args(["lsp", "--entry", "arch/index.yaml"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let stdin = child.stdin.as_mut().unwrap();
        let frame = |s: &str| format!("Content-Length: {}\r\n\r\n{}", s.len(), s);
        stdin
            .write_all(
                frame(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#).as_bytes(),
            )
            .unwrap();
        stdin
            .write_all(frame(r#"{"jsonrpc":"2.0","id":2,"method":"shutdown"}"#).as_bytes())
            .unwrap();
        stdin
            .write_all(frame(r#"{"jsonrpc":"2.0","method":"exit"}"#).as_bytes())
            .unwrap();
    }
    let lsp_out = child.wait_with_output().unwrap();
    assert!(lsp_out.status.success());
    let stdout = String::from_utf8_lossy(&lsp_out.stdout);
    assert!(stdout.contains("definitionProvider"));
    assert!(stdout.contains("hoverProvider"));
    assert!(stdout.contains("renameProvider"));
}

// @spec CLI-DOCS-01
#[test]
fn cli_docs_exports_clap_docstrings_schema_and_mcp_reference() {
    let dir = tempdir().unwrap();
    let json_path = dir.path().join("nested").join("reference.json");

    let json_out = Command::new(cli_bin())
        .args(["docs", "--format", "json", "--out"])
        .arg(&json_path)
        .output()
        .unwrap();
    assert!(
        json_out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&json_out.stderr)
    );

    let raw = fs::read_to_string(&json_path).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();

    let commands = parsed["cli"]["commands"].as_array().unwrap();
    assert_eq!(commands.len(), 11);
    for cmd in commands {
        let name = cmd["name"].as_str().unwrap();
        assert!(
            !cmd["about"].as_str().unwrap_or("").is_empty(),
            "missing about for {name}"
        );
        assert!(
            !cmd["longAbout"].as_str().unwrap_or("").is_empty(),
            "missing longAbout for {name}"
        );
        assert!(
            !cmd["examples"].as_str().unwrap_or("").is_empty(),
            "missing examples for {name}"
        );
        let args = cmd["args"].as_array().unwrap();
        assert!(!args.is_empty(), "expected args for {name}");
        if name == "serve" {
            let host_arg = args
                .iter()
                .find(|a| a["long"].as_str() == Some("--host"))
                .expect("serve command missing --host flag");
            assert_eq!(host_arg["defaultValues"][0].as_str(), Some("127.0.0.1"));
            let port_arg = args
                .iter()
                .find(|a| a["long"].as_str() == Some("--port"))
                .expect("serve command missing --port flag");
            assert_eq!(port_arg["defaultValues"][0].as_str(), Some("4040"));
        }
    }

    assert_eq!(parsed["yamlSchema"].as_array().unwrap().len(), 13);
    assert_eq!(parsed["yamlEnums"].as_array().unwrap().len(), 7);
    assert_eq!(parsed["diagnostics"].as_array().unwrap().len(), 10);
    assert_eq!(parsed["mcp"]["tools"].as_array().unwrap().len(), 5);
    assert_eq!(parsed["mcp"]["resources"].as_array().unwrap().len(), 2);

    let md_out = Command::new(cli_bin())
        .args(["docs", "--format", "md"])
        .output()
        .unwrap();
    assert!(md_out.status.success());
    let md_txt = String::from_utf8_lossy(&md_out.stdout);
    assert!(md_txt.contains("## CLI Commands"));
    assert!(md_txt.contains("### `see4spec build`"));
    assert!(md_txt.contains("## YAML Authoring Schema"));
    assert!(md_txt.contains("## YAML Enums"));
    assert!(md_txt.contains("## Diagnostics"));
    assert!(md_txt.contains("## MCP Tools"));
    assert!(md_txt.contains("## MCP Resources"));
    for cmd in commands {
        let name = cmd["name"].as_str().unwrap();
        assert!(md_txt.contains(&format!("### `see4spec {name}`")), "missing MD section for {name}");
    }
}

// @spec CLI-INIT-01
#[test]
fn cli_init_is_idempotent_and_preserves_existing_files() {
    let dir = tempdir().unwrap();
    let first = Command::new(cli_bin())
        .current_dir(dir.path())
        .args(["init", "--dir", "arch"])
        .output()
        .unwrap();
    assert!(first.status.success());

    let paths = [
        dir.path().join("arch").join("index.yaml"),
        dir.path().join("arch").join("systems").join("core.yaml"),
        dir.path().join("arch").join("flows").join("request.yaml"),
        dir.path().join("arch").join("arch.schema.json"),
    ];
    let mut originals = Vec::new();
    for p in &paths {
        let custom = format!("{}\n// custom marker\n", fs::read_to_string(p).unwrap());
        fs::write(p, &custom).unwrap();
        originals.push(custom);
    }

    let second = Command::new(cli_bin())
        .current_dir(dir.path())
        .args(["init", "--dir", "arch"])
        .output()
        .unwrap();
    assert!(second.status.success());
    for (p, expected) in paths.iter().zip(originals.iter()) {
        assert_eq!(&fs::read_to_string(p).unwrap(), expected, "init overwrote {}", p.display());
    }
}

// @spec CLI-TRACE-01
// @spec CLI-CTX-01
#[test]
fn cli_trace_context_and_check_modes_work_end_to_end() {
    let dir = tempdir().unwrap();
    let arch = dir.path().join("arch");
    let src = dir.path().join("src");
    fs::create_dir_all(&arch).unwrap();
    fs::create_dir_all(&src).unwrap();

    fs::write(
        arch.join("index.yaml"),
        r#"
version: "1"
project:
  id: cli-e2e
  name: CLI E2E
source:
  roots:
    - src
nodes:
  - id: web
    kind: container
    name: Web
    uses:
      - to: api
        label: Calls
  - id: api
    kind: container
    name: API
    specs:
      - id: API-200
        title: Responds 200
        text: Always returns 200
  - id: worker
    kind: container
    name: Worker
flows:
  - id: f1
    name: Flow 1
    steps:
      - from: api
        to: worker
        label: Undeclared edge
"#,
    )
    .unwrap();
    fs::write(
        src.join("lib.rs"),
        "// @spec API-200\n#[test]\nfn test_ok() {}\n// @spec DANGLING-1\n#[test]\nfn test_bad() {}\n",
    )
    .unwrap();
    let ctrf = dir.path().join("ctrf.json");
    fs::write(
        &ctrf,
        r#"{"results":{"tests":[{"name":"test_ok","status":"passed"}]}}"#,
    )
    .unwrap();

    // Non-strict check succeeds despite W001; --strict fails on W001
    let non_strict = Command::new(cli_bin())
        .current_dir(dir.path())
        .args(["check"])
        .output()
        .unwrap();
    assert!(non_strict.status.success());
    let strict = Command::new(cli_bin())
        .current_dir(dir.path())
        .args(["check", "--strict"])
        .output()
        .unwrap();
    assert!(!strict.status.success());

    // Trace text & json
    let tr_text = Command::new(cli_bin())
        .current_dir(dir.path())
        .args(["trace", "--results"])
        .arg(&ctrf)
        .output()
        .unwrap();
    assert!(tr_text.status.success());
    let tr_stdout = String::from_utf8_lossy(&tr_text.stdout);
    assert!(tr_stdout.contains("API-200"));
    assert!(tr_stdout.contains("DANGLING-1"));

    let tr_json = Command::new(cli_bin())
        .current_dir(dir.path())
        .args(["trace", "--format", "json", "--results"])
        .arg(&ctrf)
        .output()
        .unwrap();
    assert!(tr_json.status.success());
    let parsed_tr: serde_json::Value = serde_json::from_slice(&tr_json.stdout).unwrap();
    assert_eq!(parsed_tr["tracedSpecs"], 1);
    assert_eq!(parsed_tr["danglingCount"], 1);
    assert_eq!(parsed_tr["specs"][0]["verifyState"], "passed");

    // Context md, json, and unknown ID failure
    let ctx_md = Command::new(cli_bin())
        .current_dir(dir.path())
        .args(["context", "API-200", "--hops", "2", "--format", "md"])
        .output()
        .unwrap();
    assert!(ctx_md.status.success());
    assert!(String::from_utf8_lossy(&ctx_md.stdout).contains("API-200"));

    let ctx_json = Command::new(cli_bin())
        .current_dir(dir.path())
        .args(["context", "web", "--format", "json"])
        .output()
        .unwrap();
    assert!(ctx_json.status.success());
    let parsed_ctx: serde_json::Value = serde_json::from_slice(&ctx_json.stdout).unwrap();
    assert_eq!(parsed_ctx["centerNodes"][0]["id"], "web");

    let ctx_flow = Command::new(cli_bin())
        .current_dir(dir.path())
        .args(["context", "f1", "--format", "md"])
        .output()
        .unwrap();
    assert!(ctx_flow.status.success());
    let ctx_flow_txt = String::from_utf8_lossy(&ctx_flow.stdout);
    assert!(ctx_flow_txt.contains("Flow 1"));
    assert!(ctx_flow_txt.contains("`api`"));
    assert!(ctx_flow_txt.contains("`worker`"));

    let ctx_edge = Command::new(cli_bin())
        .current_dir(dir.path())
        .args(["context", "edge:web->api", "--format", "md"])
        .output()
        .unwrap();
    assert!(ctx_edge.status.success());
    let ctx_edge_txt = String::from_utf8_lossy(&ctx_edge.stdout);
    assert!(ctx_edge_txt.contains("## Internal Target Edges"));
    assert!(ctx_edge_txt.contains("`web` → `api`"));

    let ctx_missing = Command::new(cli_bin())
        .current_dir(dir.path())
        .args(["context", "NOPE-999"])
        .output()
        .unwrap();
    assert!(!ctx_missing.status.success());
}

#[test]
fn cli_diff_compares_real_git_commits_and_worktree() {
    let dir = tempdir().unwrap();
    let run_git = |args: &[&str]| {
        let out = Command::new("git")
            .current_dir(dir.path())
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {:?} failed: {}", args, String::from_utf8_lossy(&out.stderr));
    };

    run_git(&["init", "-b", "main"]);
    run_git(&["config", "user.email", "ci@example.com"]);
    run_git(&["config", "user.name", "CI"]);

    let arch = dir.path().join("arch");
    fs::create_dir_all(&arch).unwrap();
    fs::write(
        arch.join("index.yaml"),
        "version: '1'\nproject:\n  id: g\n  name: G\nnodes:\n  - id: a\n    kind: container\n    name: A\n",
    )
    .unwrap();
    run_git(&["add", "."]);
    run_git(&["commit", "-m", "initial"]);

    fs::write(
        arch.join("index.yaml"),
        "version: '1'\nproject:\n  id: g\n  name: G\nnodes:\n  - id: a\n    kind: container\n    name: A\n  - id: b\n    kind: container\n    name: B\n",
    )
    .unwrap();
    run_git(&["add", "."]);
    run_git(&["commit", "-m", "add b"]);

    let diff_json = Command::new(cli_bin())
        .current_dir(dir.path())
        .args(["diff", "HEAD~1", "HEAD", "--format", "json"])
        .output()
        .unwrap();
    assert!(diff_json.status.success(), "{}", String::from_utf8_lossy(&diff_json.stderr));
    let parsed: serde_json::Value = serde_json::from_slice(&diff_json.stdout).unwrap();
    assert_eq!(parsed["counts"]["added"], 1);
    assert_eq!(parsed["nodes"]["b"]["status"], "added");
}

struct ChildKillGuard(std::process::Child);
impl Drop for ChildKillGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn http_request(port: u16, method: &str, path: &str, body: Option<&str>) -> (u16, String) {
    use std::io::Read;
    use std::net::TcpStream;

    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(5)))
        .unwrap();
    let req = if let Some(b) = body {
        format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}",
            b.len()
        )
    } else {
        format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n")
    };
    stream.write_all(req.as_bytes()).unwrap();
    let mut raw = String::new();
    stream.read_to_string(&mut raw).unwrap();
    let (head, resp_body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    let status = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|c| c.parse::<u16>().ok())
        .unwrap_or(0);
    (status, resp_body.to_string())
}

// @spec CLI-SERVE-01
// @spec FLOW-SERVE-01
#[test]
fn cli_serve_handles_reload_and_layout_persistence_over_http() {
    let dir = tempdir().unwrap();
    let init_out = Command::new(cli_bin())
        .current_dir(dir.path())
        .args(["init", "--dir", "arch"])
        .output()
        .unwrap();
    assert!(init_out.status.success());

    let port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };

    let mut child = Command::new(cli_bin())
        .current_dir(dir.path())
        .args(["serve", "--entry", "arch/index.yaml", "--port"])
        .arg(port.to_string())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    // Wait for server socket readiness
    let mut ready = false;
    for _ in 0..100 {
        if let Some(status) = child.try_wait().unwrap() {
            let out = child.wait_with_output().unwrap();
            panic!(
                "see4spec serve exited early ({status}): stdout={}, stderr={}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            ready = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let _guard = ChildKillGuard(child);
    assert!(ready, "see4spec serve failed to listen on port {port}");

    let (st_html, html_body) = http_request(port, "GET", "/", None);
    assert_eq!(st_html, 200);
    assert!(html_body.contains("<arch-viewer></arch-viewer>"));

    let (st_embed, embed_body) = http_request(port, "GET", "/embed.js", None);
    assert_eq!(st_embed, 200);
    assert!(embed_body.contains("export const GRAPH_DATA"));

    let (st_ver1, ver1) = http_request(port, "GET", "/__reload", None);
    assert_eq!(st_ver1, 200);
    assert_eq!(ver1.trim(), "1");

    // Malformed JSON returns 400
    let (st_bad, _) = http_request(port, "POST", "/__layout", Some("{bad"));
    assert_eq!(st_bad, 400);

    // Valid POST /__layout persists .arch-layout.json and bumps version
    let payload = r#"{"v":1,"scopes":{"root":{"nodes":{"user":{"x":128,"y":256}}}}}"#;
    let (st_save, save_body) = http_request(port, "POST", "/__layout", Some(payload));
    assert_eq!(st_save, 200);
    let save_json: serde_json::Value = serde_json::from_str(&save_body).unwrap();
    assert_eq!(save_json["ok"], true);
    assert_eq!(save_json["version"], 2);

    let layout_file = dir.path().join("arch").join(".arch-layout.json");
    assert!(layout_file.exists());
    let saved_txt = fs::read_to_string(&layout_file).unwrap();
    assert!(saved_txt.contains("128"));

    let (st_html2, html_body2) = http_request(port, "GET", "/", None);
    assert_eq!(st_html2, 200);
    assert!(html_body2.contains("128"));

    // DELETE /__layout?scope=root clears overrides and removes empty sidecar file
    let (st_del, del_body) = http_request(port, "DELETE", "/__layout?scope=root", None);
    assert_eq!(st_del, 200);
    let del_json: serde_json::Value = serde_json::from_str(&del_body).unwrap();
    assert_eq!(del_json["ok"], true);
    assert_eq!(del_json["version"], 3);
    assert!(del_json["scope"]["nodes"].is_array());
    assert!(!layout_file.exists());
}

// @spec CLI-SERVE-01
#[test]
fn cli_serve_binds_custom_host_and_rejects_invalid_host() {
    let dir = tempdir().unwrap();
    let init_out = Command::new(cli_bin())
        .current_dir(dir.path())
        .args(["init", "--dir", "arch"])
        .output()
        .unwrap();
    assert!(init_out.status.success());

    let port = {
        let listener = std::net::TcpListener::bind("0.0.0.0:0").unwrap();
        listener.local_addr().unwrap().port()
    };

    let mut child = Command::new(cli_bin())
        .current_dir(dir.path())
        .args(["serve", "--entry", "arch/index.yaml", "--host", "0.0.0.0", "--port"])
        .arg(port.to_string())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let mut ready = false;
    for _ in 0..100 {
        if let Some(status) = child.try_wait().unwrap() {
            let out = child.wait_with_output().unwrap();
            panic!(
                "see4spec serve --host 0.0.0.0 exited early ({status}): stdout={}, stderr={}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            ready = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let _guard = ChildKillGuard(child);
    assert!(ready, "see4spec serve --host 0.0.0.0 failed to listen on port {port}");

    let (st_html, _) = http_request(port, "GET", "/", None);
    assert_eq!(st_html, 200);
    let (st_ver, ver) = http_request(port, "GET", "/__reload", None);
    assert_eq!(st_ver, 200);
    assert_eq!(ver.trim(), "1");

    let bad = Command::new(cli_bin())
        .current_dir(dir.path())
        .args([
            "serve",
            "--entry",
            "arch/index.yaml",
            "--host",
            "999.999.999.999",
            "--port",
            &port.to_string(),
        ])
        .output()
        .unwrap();
    assert!(!bad.status.success());
    let stderr = String::from_utf8_lossy(&bad.stderr);
    assert!(
        stderr.contains("failed to bind"),
        "expected bind failure error, got: {stderr}"
    );
}

// @spec FLOW-AGENT-01
#[test]
fn end_to_end_agent_sdd_context_and_mcp_flow() {
    let dir = tempdir().unwrap();
    let init_out = Command::new(cli_bin())
        .current_dir(dir.path())
        .args(["init", "--dir", "arch"])
        .output()
        .unwrap();
    assert!(init_out.status.success());

    let ctx_out = Command::new(cli_bin())
        .current_dir(dir.path())
        .args(["context", "API-HEALTH-01", "--hops", "1", "--format", "md"])
        .output()
        .unwrap();
    assert!(ctx_out.status.success());
    let cli_ctx = String::from_utf8_lossy(&ctx_out.stdout);
    assert!(cli_ctx.contains("platform.api"));

    let node_ctx = Command::new(cli_bin())
        .current_dir(dir.path())
        .args(["context", "platform.api", "--hops", "1", "--format", "md"])
        .output()
        .unwrap();
    assert!(node_ctx.status.success());
    assert!(String::from_utf8_lossy(&node_ctx.stdout).contains("API-HEALTH-01"));

    let mut child = Command::new(cli_bin())
        .current_dir(dir.path())
        .args(["mcp", "--entry", "arch/index.yaml"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(stdin, r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{}}}}"#).unwrap();
        writeln!(stdin, r#"{{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{{"name":"get_context","arguments":{{"target":"API-HEALTH-01","hops":1,"format":"md"}}}}}}"#).unwrap();
        writeln!(stdin, r#"{{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{{"name":"validate_arch","arguments":{{"strict":true,"checkTraces":true}}}}}}"#).unwrap();
    }
    let mcp_out = child.wait_with_output().unwrap();
    assert!(mcp_out.status.success());
    let stdout = String::from_utf8_lossy(&mcp_out.stdout);
    let responses: Vec<serde_json::Value> = stdout
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let mcp_ctx_text = responses
        .iter()
        .find(|r| r["id"] == 2)
        .unwrap()["result"]["content"][0]["text"]
        .as_str()
        .unwrap();
    assert_eq!(mcp_ctx_text.trim(), cli_ctx.trim());
    let valid_text = responses
        .iter()
        .find(|r| r["id"] == 3)
        .unwrap()["result"]["content"][0]["text"]
        .as_str()
        .unwrap();
    let valid_json: serde_json::Value = serde_json::from_str(valid_text).unwrap();
    assert_eq!(valid_json["valid"], true);
}

// @spec FLOW-CI-01
#[test]
fn end_to_end_ci_verification_build_and_diff_flow() {
    let dir = tempdir().unwrap();
    let arch = dir.path().join("arch");
    let src = dir.path().join("src");
    let out_dir = dir.path().join("dist");
    fs::create_dir_all(&arch).unwrap();
    fs::create_dir_all(&src).unwrap();

    fs::write(
        arch.join("index.yaml"),
        r#"
version: "1"
project:
  id: ci-flow
  name: CI Flow
source:
  roots:
    - src
nodes:
  - id: svc
    kind: container
    name: Service
    specs:
      - id: SVC-01
        title: Passes CI
        text: Verified by test
"#,
    )
    .unwrap();
    fs::write(src.join("lib.rs"), "// @spec SVC-01\n#[test]\nfn test_svc_01() {}\n").unwrap();
    let ctrf = dir.path().join("ctrf.json");
    fs::write(
        &ctrf,
        r#"{"results":{"tests":[{"name":"test_svc_01","status":"passed"}]}}"#,
    )
    .unwrap();

    let build_out = Command::new(cli_bin())
        .current_dir(dir.path())
        .args(["build", "--strict", "--emit-json", "--results"])
        .arg(&ctrf)
        .args(["--out"])
        .arg(&out_dir)
        .output()
        .unwrap();
    assert!(build_out.status.success());
    let graph: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out_dir.join("graph.json")).unwrap()).unwrap();
    assert_eq!(graph["specs"]["SVC-01"]["verifyState"], "passed");

    let diff_out = Command::new(cli_bin())
        .current_dir(dir.path())
        .args(["diff", "arch/index.yaml", "arch/index.yaml", "--format", "md"])
        .output()
        .unwrap();
    assert!(diff_out.status.success());
    assert!(String::from_utf8_lossy(&diff_out.stdout).contains("No architectural or specification changes detected"));

    let base_arch = dir.path().join("base-index.yaml");
    let head_arch = dir.path().join("head-index.yaml");
    fs::write(
        &base_arch,
        "version: \"1\"\nproject:\n  id: ci-flow\n  name: CI Flow\nnodes:\n  - id: svc\n    kind: container\n    name: Service\n  - id: old\n    kind: container\n    name: Old\n",
    )
    .unwrap();
    fs::write(
        &head_arch,
        "version: \"1\"\nproject:\n  id: ci-flow\n  name: CI Flow\nnodes:\n  - id: svc\n    kind: container\n    name: Service\n    summary: Updated\n  - id: new_svc\n    kind: container\n    name: New Service\n",
    )
    .unwrap();
    let delta_out = Command::new(cli_bin())
        .current_dir(dir.path())
        .args([
            "diff",
            base_arch.to_str().unwrap(),
            head_arch.to_str().unwrap(),
            "--format",
            "md",
        ])
        .output()
        .unwrap();
    assert!(delta_out.status.success());
    let delta_txt = String::from_utf8_lossy(&delta_out.stdout);
    assert!(delta_txt.contains("+ ADDED"));
    assert!(delta_txt.contains("~ MODIFIED"));
    assert!(delta_txt.contains("- REMOVED"));
}

// @spec SYS-PLAT-01
#[test]
fn dogfood_repository_compiles_cleanly_with_full_feature_coverage() {
    use see4spec_core::ir::{NodeKind, VerifyState};
    use see4spec_core::loader::load_project;
    use see4spec_core::schema::export_json_schema;
    use see4spec_core::validate::{compile_project, DiagnosticSeverity};
    use see4spec_layout::{layout_graph_with_overrides, load_layout_overrides};
    use see4spec_trace::{
        extract_l4_nodes, hydrate_and_import_specs, list_markdown_headings, scan_traces,
    };
    use std::collections::HashSet;
    use std::path::PathBuf;

    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    let entry = repo_root.join("arch").join("index.yaml");

    let loaded = load_project(&entry).expect("dogfood arch/index.yaml failed to load");
    let mut compiled = compile_project(&loaded, true);
    assert!(
        compiled.diagnostics.is_empty(),
        "unexpected strict diagnostics: {:?}",
        compiled.diagnostics
    );

    let roots = compiled.source_roots.clone();
    hydrate_and_import_specs(&mut compiled.graph, &roots, &repo_root);
    extract_l4_nodes(&mut compiled.graph, &repo_root);
    let trace_report = scan_traces(&mut compiled.graph, &roots, &repo_root);
    assert!(
        trace_report.dangling.is_empty(),
        "dangling @spec tags in dogfood repo: {:?}",
        trace_report.dangling
    );

    // Every spec in the dogfood repo must be traced (0 untraced specs)
    let untraced: Vec<&str> = compiled
        .graph
        .specs
        .values()
        .filter(|s| s.verify_state == VerifyState::Untraced)
        .map(|s| s.id.as_str())
        .collect();
    assert!(untraced.is_empty(), "untraced specs in dogfood repo: {:?}", untraced);

    // Schema file matches live schemars output
    let schema_disk = fs::read_to_string(repo_root.join("arch").join("arch.schema.json")).unwrap();
    let schema_gen = export_json_schema().unwrap();
    assert_eq!(schema_disk, schema_gen, "arch/arch.schema.json is out of date");

    // Layout sidecar loads cleanly with v=1 and no stale node IDs, and every scope has 0 overlaps
    let layout_path = repo_root.join("arch").join(".arch-layout.json");
    let overrides = load_layout_overrides(&layout_path)
        .unwrap()
        .expect("arch/.arch-layout.json should exist");
    assert_eq!(overrides.v, 1);
    for (scope_id, scope_ovr) in &overrides.scopes {
        assert!(
            scope_id == "root" || compiled.graph.nodes.contains_key(scope_id),
            "stale scope ID in .arch-layout.json: {scope_id}"
        );
        for nid in scope_ovr.nodes.keys() {
            assert!(
                compiled.graph.nodes.contains_key(nid),
                "stale node ID in .arch-layout.json: {nid}"
            );
        }
    }
    layout_graph_with_overrides(&mut compiled.graph, Some(&overrides));

    for scope in compiled.graph.scopes.values() {
        for i in 0..scope.nodes.len() {
            for j in (i + 1)..scope.nodes.len() {
                let a = &scope.nodes[i];
                let b = &scope.nodes[j];
                let overlaps = a.x < b.x + b.width
                    && a.x + a.width > b.x
                    && a.y < b.y + b.height
                    && a.y + a.height > b.y;
                assert!(
                    !overlaps,
                    "overlap in scope {} between {} and {}",
                    scope.scope_id, a.node_id, b.node_id
                );
            }
        }
        for edge in &scope.edges {
            for pair in edge.points.windows(2) {
                let dx = (pair[0].x - pair[1].x).abs();
                let dy = (pair[0].y - pair[1].y).abs();
                assert!(dx < 1e-6 || dy < 1e-6, "non-orthogonal segment in {}", scope.scope_id);
            }
        }
    }

    // W003-clean: every Markdown spec_ref section exists
    for sp in compiled.graph.specs.values() {
        if let Some(sr) = &sp.source_ref {
            if let (Some(fs_path), Some(sec)) = (&sr.fs_path, &sr.section) {
                if fs_path.extension().and_then(|e| e.to_str()) == Some("md") {
                    let md = fs::read_to_string(fs_path).unwrap();
                    let headings = list_markdown_headings(&md);
                    assert!(
                        headings.iter().any(|h| h.slug == *sec || h.title.eq_ignore_ascii_case(sec)),
                        "missing Markdown section #{sec} in {}",
                        fs_path.display()
                    );
                }
            }
        }
    }

    // W004-clean: every non-contract YAML under arch/ is imported
    let watched: HashSet<PathBuf> = loaded
        .watched_paths
        .iter()
        .filter_map(|p| fs::canonicalize(p).ok())
        .collect();
    fn check_arch_yamls(dir: &std::path::Path, watched: &HashSet<PathBuf>) {
        for entry in fs::read_dir(dir).unwrap().flatten() {
            let p = entry.path();
            if p.is_dir() {
                if p.file_name().and_then(|n| n.to_str()) == Some("contracts") {
                    continue;
                }
                check_arch_yamls(&p, watched);
            } else if p.extension().and_then(|e| e.to_str()).is_some_and(|e| e == "yaml" || e == "yml") {
                let canon = fs::canonicalize(&p).unwrap();
                assert!(watched.contains(&canon), "unimported arch YAML: {}", p.display());
            }
        }
    }
    check_arch_yamls(&repo_root.join("arch"), &watched);

    // W005-clean: no two components share an identical source path
    let mut comp_sources = HashSet::new();
    for node in compiled.graph.nodes.values() {
        if node.kind == NodeKind::Component {
            if let Some(srcs) = &node.source {
                for s in srcs {
                    assert!(comp_sources.insert(s.clone()), "duplicate component source path: {s}");
                }
            }
        }
    }

    // Full feature coverage assertions
    let node_kinds: HashSet<String> = compiled
        .graph
        .nodes
        .values()
        .map(|n| format!("{:?}", n.kind))
        .collect();
    assert_eq!(node_kinds.len(), 5, "expected all 5 NodeKinds, got {:?}", node_kinds);

    let levels: HashSet<String> = compiled
        .graph
        .specs
        .values()
        .map(|s| format!("{:?}", s.level))
        .collect();
    assert_eq!(levels.len(), 6, "expected all 6 SpecLevels, got {:?}", levels);

    let kinds: HashSet<String> = compiled
        .graph
        .specs
        .values()
        .map(|s| format!("{:?}", s.kind))
        .collect();
    assert_eq!(kinds.len(), 5, "expected all 5 SpecKinds, got {:?}", kinds);

    let shapes: HashSet<String> = compiled
        .graph
        .nodes
        .values()
        .map(|n| format!("{:?}", n.shape))
        .collect();
    assert_eq!(shapes.len(), 7, "expected all 7 NodeShapes, got {:?}", shapes);

    assert!(compiled.graph.edges.values().any(|e| e.r#async == Some(true)));
    let contract_formats: HashSet<&str> = compiled
        .graph
        .edges
        .values()
        .filter_map(|e| e.contract.as_ref()?.format.as_deref())
        .collect();
    for fmt in ["openapi", "asyncapi", "markdown"] {
        assert!(contract_formats.contains(fmt), "missing contract format {fmt}");
    }

    assert!(compiled.graph.flows.len() >= 5);
    assert!(compiled
        .graph
        .nodes
        .values()
        .any(|n| n.kind == NodeKind::Code && n.auto_extracted != Some(true)));
    assert!(compiled
        .graph
        .nodes
        .values()
        .any(|n| n.kind == NodeKind::Code && n.auto_extracted == Some(true)));

    // Multi-language traces exist across .rs, .ts, .js/.mjs, and .py
    let traced_exts: HashSet<&str> = compiled
        .graph
        .specs
        .values()
        .flat_map(|s| s.traces.iter())
        .filter_map(|t| t.file.rsplit('.').next())
        .collect();
    assert!(traced_exts.contains("rs"));
    assert!(traced_exts.contains("ts"));
    assert!(traced_exts.contains("py"));
    assert!(traced_exts.contains("js") || traced_exts.contains("mjs"));
    let _ = DiagnosticSeverity::Error; // keep import clean
}
