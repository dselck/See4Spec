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
    assert!(stderr.contains("UNKNOWN-99"));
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
    assert!(md_txt.contains("## Diagnostics"));
}
