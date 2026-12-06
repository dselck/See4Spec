use see4spec_core::ir::{recompute_verification_rollups, CompiledGraph, TestResultStatus, TestTraceResult};
use quick_xml::events::Event;
use quick_xml::Reader;
use serde::Deserialize;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct ExecutedTestCase {
    pub name: String,
    pub classname: Option<String>,
    pub file: Option<String>,
    pub status: TestResultStatus,
    pub duration_ms: Option<u64>,
    pub message: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CtrfRoot {
    results: CtrfResults,
}

#[derive(Debug, Deserialize)]
struct CtrfResults {
    tests: Vec<CtrfTest>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CtrfTest {
    name: String,
    status: String,
    duration: Option<f64>,
    file_path: Option<String>,
    suite: Option<String>,
    message: Option<String>,
}

pub fn ingest_results(graph: &mut CompiledGraph, paths: &[impl AsRef<Path>]) -> Result<usize, String> {
    let mut all_cases = Vec::new();
    for path in paths {
        let p = path.as_ref();
        let raw = fs::read_to_string(p)
            .map_err(|e| format!("Failed to read test report `{}`: {e}", p.display()))?;
        let trimmed = raw.trim_start();
        if trimmed.starts_with('{') {
            all_cases.extend(parse_ctrf_json(&raw).map_err(|e| {
                format!("Failed to parse CTRF JSON `{}`: {e}", p.display())
            })?);
        } else if trimmed.starts_with('<') {
            all_cases.extend(parse_junit_xml(&raw).map_err(|e| {
                format!("Failed to parse JUnit XML `{}`: {e}", p.display())
            })?);
        } else {
            return Err(format!(
                "Unrecognized test report format in `{}` (expected JUnit XML or CTRF JSON)",
                p.display()
            ));
        }
    }

    let mut matched = 0usize;
    for spec in graph.specs.values_mut() {
        for trace in &mut spec.traces {
            if let Some(case) = find_matching_case(trace, &all_cases) {
                trace.result = Some(TestTraceResult {
                    status: case.status,
                    duration_ms: case.duration_ms,
                    message: case.message.clone(),
                });
                matched += 1;
            }
        }
    }

    recompute_verification_rollups(graph);
    Ok(matched)
}

fn find_matching_case<'a>(
    trace: &see4spec_core::ir::TestTrace,
    cases: &'a [ExecutedTestCase],
) -> Option<&'a ExecutedTestCase> {
    let sym = trace.symbol.trim();
    if sym.is_empty() {
        return None;
    }

    // 1. Exact symbol + file match
    if let Some(c) = cases.iter().find(|c| {
        name_matches(&c.name, sym)
            && c.file
                .as_deref()
                .is_some_and(|f| trace.file.ends_with(f) || f.ends_with(&trace.file))
    }) {
        return Some(c);
    }

    // 2. Symbol match (handles Rust `module::tests::fn_name` or exact JS test titles)
    cases.iter().find(|c| name_matches(&c.name, sym))
}

fn name_matches(case_name: &str, symbol: &str) -> bool {
    if case_name == symbol {
        return true;
    }
    if let Some(tail) = case_name.rsplit("::").next() {
        if tail == symbol {
            return true;
        }
    }
    false
}

pub fn parse_ctrf_json(raw: &str) -> Result<Vec<ExecutedTestCase>, serde_json::Error> {
    let root: CtrfRoot = serde_json::from_str(raw)?;
    Ok(root
        .results
        .tests
        .into_iter()
        .map(|t| {
            let status = match t.status.to_ascii_lowercase().as_str() {
                "passed" => TestResultStatus::Passed,
                "failed" => TestResultStatus::Failed,
                _ => TestResultStatus::Skipped,
            };
            ExecutedTestCase {
                name: t.name,
                classname: t.suite,
                file: t.file_path,
                status,
                duration_ms: t.duration.map(|d| d.round() as u64),
                message: t.message,
            }
        })
        .collect())
}

pub fn parse_junit_xml(raw: &str) -> Result<Vec<ExecutedTestCase>, String> {
    let mut reader = Reader::from_str(raw);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();
    let mut cases = Vec::new();
    let mut current: Option<ExecutedTestCase> = None;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => match e.name().as_ref() {
                b"testcase" => {
                    current = Some(build_testcase_from_attrs(&e)?);
                }
                b"failure" | b"error" => {
                    if let Some(tc) = current.as_mut() {
                        tc.status = TestResultStatus::Failed;
                        for attr in e.attributes().flatten() {
                            if attr.key.as_ref() == b"message" {
                                tc.message = Some(
                                    String::from_utf8_lossy(&attr.value).to_string(),
                                );
                            }
                        }
                    }
                }
                b"skipped" => {
                    if let Some(tc) = current.as_mut() {
                        tc.status = TestResultStatus::Skipped;
                    }
                }
                _ => {}
            },
            Ok(Event::Empty(e)) => match e.name().as_ref() {
                b"testcase" => {
                    cases.push(build_testcase_from_attrs(&e)?);
                }
                b"failure" | b"error" => {
                    if let Some(tc) = current.as_mut() {
                        tc.status = TestResultStatus::Failed;
                    }
                }
                b"skipped" => {
                    if let Some(tc) = current.as_mut() {
                        tc.status = TestResultStatus::Skipped;
                    }
                }
                _ => {}
            },
            Ok(Event::End(e)) => {
                if e.name().as_ref() == b"testcase" {
                    if let Some(tc) = current.take() {
                        cases.push(tc);
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("XML parse error: {e}")),
            _ => {}
        }
        buf.clear();
    }

    Ok(cases)
}

fn build_testcase_from_attrs(
    e: &quick_xml::events::BytesStart<'_>,
) -> Result<ExecutedTestCase, String> {
    let mut name = String::new();
    let mut classname = None;
    let mut file = None;
    let mut duration_ms = None;

    for attr in e.attributes().flatten() {
        let val = String::from_utf8_lossy(&attr.value).to_string();
        match attr.key.as_ref() {
            b"name" => name = val,
            b"classname" => classname = Some(val),
            b"file" => file = Some(val),
            b"time" => {
                if let Ok(secs) = val.parse::<f64>() {
                    duration_ms = Some((secs * 1000.0).round() as u64);
                }
            }
            _ => {}
        }
    }

    Ok(ExecutedTestCase {
        name,
        classname,
        file,
        status: TestResultStatus::Passed,
        duration_ms,
        message: None,
    })
}
