use crate::run_pipeline;
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use see4spec_bundle::{render_embed_js, render_standalone_html};
use see4spec_layout::load_layout_overrides;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::thread::JoinHandle;

fn is_relevant_fs_event(res: &Result<notify::Event, notify::Error>) -> bool {
    match res {
        Ok(ev) => matches!(
            ev.kind,
            notify::EventKind::Create(_)
                | notify::EventKind::Modify(_)
                | notify::EventKind::Remove(_)
        ),
        Err(_) => false,
    }
}

pub(crate) struct WatcherConfig {
    pub(crate) entry_buf: PathBuf,
    pub(crate) results_buf: Vec<PathBuf>,
    pub(crate) watch_layout_path: PathBuf,
    pub(crate) watched_paths: Vec<PathBuf>,
    pub(crate) source_roots: Vec<PathBuf>,
    pub(crate) reload_script: &'static str,
    pub(crate) watch_state: Arc<RwLock<(String, String)>>,
    pub(crate) watch_ver: Arc<AtomicU64>,
}

pub(crate) fn spawn_watcher(cfg: WatcherConfig) -> JoinHandle<()> {
    let WatcherConfig {
        entry_buf,
        results_buf,
        watch_layout_path,
        watched_paths,
        source_roots,
        reload_script,
        watch_state,
        watch_ver,
    } = cfg;
    std::thread::spawn(move || {
        let (tx, rx) = std::sync::mpsc::channel();
        let Ok(mut watcher) = RecommendedWatcher::new(tx, notify::Config::default()) else {
            return;
        };
        if let Some(arch_dir) = entry_buf.parent() {
            let _ = watcher.watch(arch_dir, RecursiveMode::Recursive);
        }
        if let Some(layout_dir) = watch_layout_path.parent() {
            if !layout_dir.as_os_str().is_empty() && layout_dir.exists() {
                let _ = watcher.watch(layout_dir, RecursiveMode::NonRecursive);
            }
        }
        for p in &watched_paths {
            let _ = watcher.watch(p, RecursiveMode::NonRecursive);
        }
        for r in &source_roots {
            if r.exists() {
                let _ = watcher.watch(r, RecursiveMode::Recursive);
            }
        }
        while let Ok(event_res) = rx.recv() {
            let mut relevant = is_relevant_fs_event(&event_res);
            std::thread::sleep(std::time::Duration::from_millis(120));
            while let Ok(more) = rx.try_recv() {
                if is_relevant_fs_event(&more) {
                    relevant = true;
                }
            }
            if !relevant {
                continue;
            }
            let overrides = load_layout_overrides(&watch_layout_path).ok().flatten();
            if let Ok(res) = run_pipeline(
                &entry_buf,
                &results_buf,
                false,
                true,
                true,
                overrides.as_ref(),
            ) {
                if !res.has_errors {
                    if let (Ok(html), Ok(embed)) = (
                        render_standalone_html(&res.graph, Some(reload_script)),
                        render_embed_js(&res.graph),
                    ) {
                        if let Ok(mut guard) = watch_state.write() {
                            if guard.0 != html || guard.1 != embed {
                                *guard = (html, embed);
                                let next_v = watch_ver.fetch_add(1, Ordering::SeqCst) + 1;
                                println!("Rebuilt architecture (v{next_v})");
                            }
                        }
                    }
                }
            }
        }
    })
}
