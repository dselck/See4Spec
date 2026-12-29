use crate::watcher::{spawn_watcher, WatcherConfig};
use crate::{resolve_layout_path, run_pipeline};
use see4spec_bundle::{render_embed_js, render_standalone_html};
use see4spec_core::ir::CompiledGraph;
use see4spec_layout::{
    load_layout_overrides, merge_scope_overrides, save_layout_overrides, LayoutOverrides,
};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use tiny_http::{Header, Method, Response, Server, StatusCode};

fn percent_decode(s: &str) -> String {
    let mut bytes = Vec::with_capacity(s.len());
    let raw = s.as_bytes();
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%' && i + 2 < raw.len() {
            if let Ok(hex) = std::str::from_utf8(&raw[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    bytes.push(val);
                    i += 3;
                    continue;
                }
            }
        } else if raw[i] == b'+' {
            bytes.push(b' ');
            i += 1;
            continue;
        }
        bytes.push(raw[i]);
        i += 1;
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn query_param(query: &str, name: &str) -> Option<String> {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == name {
                return Some(percent_decode(v));
            }
        }
    }
    None
}

fn format_bind_addr(host: &str, port: u16) -> String {
    let trimmed = host.trim();
    if trimmed.starts_with('[') && trimmed.ends_with(']') {
        format!("{trimmed}:{port}")
    } else if trimmed.parse::<std::net::Ipv6Addr>().is_ok() || trimmed.contains(':') {
        format!("[{trimmed}]:{port}")
    } else {
        format!("{trimmed}:{port}")
    }
}

pub(crate) fn cmd_serve(
    entry: &Path,
    host: &str,
    port: u16,
    results: &[PathBuf],
    layout: Option<&Path>,
) -> i32 {
    let layout_path = resolve_layout_path(entry, layout);
    const RELOAD_SCRIPT: &str = r#"<script>
(function() {
  window.__SEE4SPEC_SERVE__ = true;
  let ver = null;
  window.__SEE4SPEC_SET_VERSION__ = function(v) { ver = String(v); };
  setInterval(async () => {
    try {
      const r = await fetch('/__reload', { cache: 'no-store' });
      const v = await r.text();
      if (ver !== null && v !== ver) location.reload();
      ver = v;
    } catch {}
  }, 800);
})();
</script>"#;

    struct ServeArtifacts {
        html: String,
        embed: String,
        graph: CompiledGraph,
        watched_paths: Vec<PathBuf>,
        source_roots: Vec<PathBuf>,
    }

    let build_artifacts = || -> Result<ServeArtifacts, String> {
        let overrides = load_layout_overrides(&layout_path)?;
        let res = run_pipeline(entry, results, false, true, true, overrides.as_ref())
            .map_err(|_| "Architecture compilation failed".to_string())?;
        if res.has_errors {
            return Err("Architecture validation reported errors".to_string());
        }
        let html = render_standalone_html(&res.graph, Some(RELOAD_SCRIPT))
            .map_err(|e| e.to_string())?;
        let embed = render_embed_js(&res.graph).map_err(|e| e.to_string())?;
        Ok(ServeArtifacts {
            html,
            embed,
            graph: res.graph,
            watched_paths: res.watched_paths,
            source_roots: res.source_roots,
        })
    };

    let init = match build_artifacts() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };

    let state = Arc::new(RwLock::new((init.html, init.embed)));
    let version = Arc::new(AtomicU64::new(1));

    let _watcher_handle = spawn_watcher(WatcherConfig {
        entry_buf: entry.to_path_buf(),
        results_buf: results.to_vec(),
        watch_layout_path: layout_path.clone(),
        watched_paths: init.watched_paths,
        source_roots: init.source_roots,
        reload_script: RELOAD_SCRIPT,
        watch_state: Arc::clone(&state),
        watch_ver: Arc::clone(&version),
    });

    let addr = format_bind_addr(host, port);
    let server = match Server::http(&addr) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: failed to bind `{addr}`: {e}");
            return 1;
        }
    };
    println!("Serving architecture explorer at http://{addr}");

    for mut req in server.incoming_requests() {
        let full_url = req.url().to_string();
        let (url, query) = full_url.split_once('?').unwrap_or((full_url.as_str(), ""));
        if url == "/__reload" {
            let v = version.load(Ordering::SeqCst).to_string();
            let _ = req.respond(Response::from_string(v));
            continue;
        }
        if url == "/__layout" && *req.method() == Method::Post {
            let mut body = String::new();
            const MAX_BODY: u64 = 2 * 1024 * 1024;
            if req.as_reader().take(MAX_BODY + 1).read_to_string(&mut body).is_err()
                || body.len() as u64 > MAX_BODY
            {
                let _ = req.respond(
                    Response::from_string(r#"{"error":"Invalid or oversized payload"}"#)
                        .with_status_code(StatusCode(400)),
                );
                continue;
            }
            let incoming: LayoutOverrides = match serde_json::from_str(&body) {
                Ok(v) => v,
                Err(e) => {
                    let _ = req.respond(
                        Response::from_string(
                            serde_json::json!({ "error": format!("Invalid JSON: {e}") }).to_string(),
                        )
                        .with_status_code(StatusCode(400)),
                    );
                    continue;
                }
            };
            let mut existing = load_layout_overrides(&layout_path)
                .ok()
                .flatten()
                .unwrap_or_default();
            merge_scope_overrides(&mut existing, incoming);
            if let Err(e) = save_layout_overrides(&layout_path, &existing) {
                let _ = req.respond(
                    Response::from_string(serde_json::json!({ "error": e }).to_string())
                        .with_status_code(StatusCode(500)),
                );
                continue;
            }
            match build_artifacts() {
                Ok(built) => {
                    if let Ok(mut guard) = state.write() {
                        *guard = (built.html, built.embed);
                    }
                    let next_v = version.fetch_add(1, Ordering::SeqCst) + 1;
                    let json_resp = serde_json::json!({ "ok": true, "version": next_v }).to_string();
                    let resp = Response::from_string(json_resp).with_header(
                        Header::from_bytes("Content-Type", "application/json; charset=utf-8").unwrap(),
                    );
                    let _ = req.respond(resp);
                }
                Err(e) => {
                    let _ = req.respond(
                        Response::from_string(serde_json::json!({ "error": e }).to_string())
                            .with_status_code(StatusCode(500)),
                    );
                }
            }
            continue;
        }
        if url == "/__layout" && *req.method() == Method::Delete {
            let scope_param = query_param(query, "scope");
            let mut existing = load_layout_overrides(&layout_path)
                .ok()
                .flatten()
                .unwrap_or_default();
            if let Some(ref sid) = scope_param {
                existing.scopes.remove(sid);
            } else {
                existing.scopes.clear();
            }
            if let Err(e) = save_layout_overrides(&layout_path, &existing) {
                let _ = req.respond(
                    Response::from_string(serde_json::json!({ "error": e }).to_string())
                        .with_status_code(StatusCode(500)),
                );
                continue;
            }
            match build_artifacts() {
                Ok(built) => {
                    if let Ok(mut guard) = state.write() {
                        *guard = (built.html, built.embed);
                    }
                    let next_v = version.fetch_add(1, Ordering::SeqCst) + 1;
                    let scope_layout = scope_param
                        .as_deref()
                        .and_then(|sid| built.graph.scopes.get(sid));
                    let json_resp = serde_json::json!({
                        "ok": true,
                        "version": next_v,
                        "scope": scope_layout,
                    })
                    .to_string();
                    let resp = Response::from_string(json_resp).with_header(
                        Header::from_bytes("Content-Type", "application/json; charset=utf-8").unwrap(),
                    );
                    let _ = req.respond(resp);
                }
                Err(e) => {
                    let _ = req.respond(
                        Response::from_string(serde_json::json!({ "error": e }).to_string())
                            .with_status_code(StatusCode(500)),
                    );
                }
            }
            continue;
        }
        if url == "/embed.js" {
            let embed = state
                .read()
                .map(|g| g.1.clone())
                .unwrap_or_default();
            let resp = Response::from_string(embed).with_header(
                Header::from_bytes("Content-Type", "application/javascript; charset=utf-8").unwrap(),
            );
            let _ = req.respond(resp);
            continue;
        }
        let html = state
            .read()
            .map(|g| g.0.clone())
            .unwrap_or_default();
        let resp = Response::from_string(html).with_header(
            Header::from_bytes("Content-Type", "text/html; charset=utf-8").unwrap(),
        );
        let _ = req.respond(resp);
    }

    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serve_helpers_decode_query_params() {
        assert_eq!(percent_decode("hello%20world+ok%2F1"), "hello world ok/1");
        assert_eq!(
            query_param("a=1&scope=see4spec.core&b=2", "scope").as_deref(),
            Some("see4spec.core")
        );
        assert_eq!(query_param("a=1", "missing"), None);
    }

    // @spec CLI-SERVE-01
    #[test]
    fn format_bind_addr_handles_ipv4_hostnames_and_ipv6() {
        assert_eq!(format_bind_addr("127.0.0.1", 4040), "127.0.0.1:4040");
        assert_eq!(format_bind_addr("0.0.0.0", 8080), "0.0.0.0:8080");
        assert_eq!(format_bind_addr("localhost", 4040), "localhost:4040");
        assert_eq!(format_bind_addr("  0.0.0.0  ", 4040), "0.0.0.0:4040");
        assert_eq!(format_bind_addr("::", 4040), "[::]:4040");
        assert_eq!(format_bind_addr("::1", 4040), "[::1]:4040");
        assert_eq!(format_bind_addr("[::1]", 4040), "[::1]:4040");
    }
}
