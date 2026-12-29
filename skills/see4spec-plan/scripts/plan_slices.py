#!/usr/bin/env python3
"""Compute topological implementation waves from a See4Spec architecture model.

Compiles the project into a temporary `graph.json` via `see4spec build --emit-json`,
identifies implementable C4 work units (`component` nodes, or `container` nodes
without architectural component children), lifts edges onto those units, detects
dependency cycles via Tarjan SCCs, maps every spec ID to its declaring `file:line`,
resolves contract paths relative to the workspace root, and groups slices into
parallelizable Wave 0..K plus a Final Wave for end-to-end flow specs.

Python 3 stdlib only.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
import tempfile
from collections import defaultdict, deque
from pathlib import Path
from typing import Any

SPEC_ID_RE = re.compile(r'^\s*-?\s*id:\s*["\']?([A-Za-z0-9_.-]+)["\']?\s*(?:#.*)?$')


def run_build(see4spec_bin: str, entry: Path, out_dir: Path) -> dict[str, Any]:
    cmd = [
        see4spec_bin,
        "build",
        "--entry",
        str(entry),
        "--out",
        str(out_dir),
        "--emit-json",
    ]
    proc = subprocess.run(cmd, capture_output=True, text=True)
    if proc.returncode != 0:
        sys.stderr.write(f"error: failed to compile architecture via: {' '.join(cmd)}\n")
        if proc.stdout:
            sys.stderr.write(proc.stdout)
        if proc.stderr:
            sys.stderr.write(proc.stderr)
        sys.exit(proc.returncode or 1)
    graph_path = out_dir / "graph.json"
    if not graph_path.exists():
        sys.stderr.write(f"error: expected {graph_path} to be generated\n")
        sys.exit(1)
    return json.loads(graph_path.read_text(encoding="utf-8"))


def find_spec_locations(arch_dir: Path, workspace_root: Path, known_spec_ids: set[str]) -> dict[str, str]:
    """Scan YAML files under `arch_dir` (excluding `contracts/`) for `id: <SPEC_ID>` line locations."""
    locations: dict[str, str] = {}
    if not arch_dir.exists():
        return locations
    for yaml_path in sorted(arch_dir.rglob("*")):
        if not yaml_path.is_file() or yaml_path.suffix.lower() not in (".yaml", ".yml"):
            continue
        if "contracts" in yaml_path.parts:
            continue
        try:
            rel = yaml_path.resolve().relative_to(workspace_root.resolve()).as_posix()
        except ValueError:
            rel = yaml_path.as_posix()
        try:
            lines = yaml_path.read_text(encoding="utf-8").splitlines()
        except OSError:
            continue
        for lineno, line in enumerate(lines, start=1):
            m = SPEC_ID_RE.match(line)
            if not m:
                continue
            sid = m.group(1)
            if sid in known_spec_ids and sid not in locations:
                locations[sid] = f"{rel}:{lineno}"
    return locations


def resolve_contract_display(raw_path: str, arch_dir: Path, workspace_root: Path) -> str:
    """Resolve a YAML-relative contract path cleanly relative to `workspace_root` when present."""
    raw_name = Path(raw_path).name
    candidates: list[Path] = [
        workspace_root / raw_path,
        arch_dir / raw_path,
        arch_dir / "contracts" / raw_name,
    ]
    # Also check one level deep inside arch_dir subdirectories (e.g. arch/systems/../contracts/x.yaml)
    if arch_dir.exists():
        for child in sorted(arch_dir.iterdir()):
            if child.is_dir():
                candidates.append(child / raw_path)

    ws_resolved = workspace_root.resolve()
    for cand in candidates:
        try:
            norm = Path(os.path.normpath(str(cand)))
            if norm.exists():
                try:
                    return norm.resolve().relative_to(ws_resolved).as_posix()
                except ValueError:
                    return norm.as_posix()
        except OSError:
            continue
    return raw_path


def is_spec_pending(spec: dict[str, Any]) -> bool:
    status = str(spec.get("status", "")).lower()
    verify = str(spec.get("verifyState", "")).lower()
    return status == "draft" or verify in ("untraced", "failed")


def non_auto_children(node: dict[str, Any], nodes: dict[str, Any]) -> list[dict[str, Any]]:
    result = []
    for cid in node.get("children", []):
        child = nodes.get(cid)
        if not child or child.get("autoExtracted") is True:
            continue
        result.append(child)
    return result


def identify_work_units(graph: dict[str, Any]) -> tuple[set[str], dict[str, str]]:
    """Return (work_unit_ids, node_id -> owning_work_unit_id)."""
    nodes: dict[str, Any] = graph.get("nodes", {})
    units: set[str] = set()

    for nid, node in nodes.items():
        if node.get("external") is True:
            continue
        kind = str(node.get("kind", "")).lower()
        if kind == "component":
            units.add(nid)
        elif kind == "container":
            arch_children = [
                c for c in non_auto_children(node, nodes)
                if str(c.get("kind", "")).lower() == "component"
            ]
            if not arch_children:
                units.add(nid)

    owner: dict[str, str] = {}
    for nid in nodes:
        curr: str | None = nid
        seen: set[str] = set()
        while curr and curr not in seen:
            seen.add(curr)
            if curr in units:
                owner[nid] = curr
                break
            curr = nodes.get(curr, {}).get("parent")
    return units, owner


def collect_descendant_units(
    root_id: str,
    nodes: dict[str, Any],
    units: set[str],
    owner: dict[str, str],
) -> set[str]:
    selected: set[str] = set()
    if root_id in owner:
        selected.add(owner[root_id])
        return selected
    queue = deque([root_id])
    seen: set[str] = set()
    while queue:
        nid = queue.popleft()
        if nid in seen:
            continue
        seen.add(nid)
        if nid in units:
            selected.add(nid)
        for cid in nodes.get(nid, {}).get("children", []):
            queue.append(cid)
    return selected


def select_target_units(
    target: str,
    graph: dict[str, Any],
    units: set[str],
    owner: dict[str, str],
) -> tuple[set[str], set[str]]:
    """Return (selected_work_unit_ids, selected_flow_ids)."""
    nodes = graph.get("nodes", {})
    edges = graph.get("edges", {})
    specs = graph.get("specs", {})
    flows = graph.get("flows", {})

    if target in nodes:
        return collect_descendant_units(target, nodes, units, owner), set()

    if target in flows:
        sel: set[str] = set()
        for st in flows[target].get("steps", []):
            for end in (st.get("from"), st.get("to")):
                if end in owner:
                    sel.add(owner[end])
        return sel, {target}

    if target in specs:
        sp = specs[target]
        t = sp.get("target", {})
        ttype = t.get("type")
        tid = t.get("id", "")
        if ttype == "node":
            return collect_descendant_units(tid, nodes, units, owner), set()
        if ttype == "edge" and tid in edges:
            e = edges[tid]
            sel = set()
            for end in (e.get("from"), e.get("to")):
                if end in owner:
                    sel.add(owner[end])
            return sel, set()
        if ttype == "flow" and tid in flows:
            sel = set()
            for st in flows[tid].get("steps", []):
                for end in (st.get("from"), st.get("to")):
                    if end in owner:
                        sel.add(owner[end])
            return sel, {tid}

    sys.stderr.write(f"error: target `{target}` not found as node, spec, or flow ID\n")
    sys.exit(1)


def tarjan_scc(nodes: list[str], adj: dict[str, set[str]]) -> list[list[str]]:
    index = 0
    indices: dict[str, int] = {}
    lowlink: dict[str, int] = {}
    stack: list[str] = []
    on_stack: set[str] = set()
    sccs: list[list[str]] = []

    def strongconnect(v: str) -> None:
        nonlocal index
        indices[v] = index
        lowlink[v] = index
        index += 1
        stack.append(v)
        on_stack.add(v)

        for w in sorted(adj.get(v, set())):
            if w not in indices:
                strongconnect(w)
                lowlink[v] = min(lowlink[v], lowlink[w])
            elif w in on_stack:
                lowlink[v] = min(lowlink[v], indices[w])

        if lowlink[v] == indices[v]:
            comp: list[str] = []
            while True:
                w = stack.pop()
                on_stack.remove(w)
                comp.append(w)
                if w == v:
                    break
            sccs.append(sorted(comp))

    for v in sorted(nodes):
        if v not in indices:
            strongconnect(v)
    return sccs


def compute_waves(
    unit_ids: list[str],
    deps: dict[str, set[str]],
) -> tuple[list[list[str]], list[list[str]]]:
    """Compute parallel topological waves over unit SCCs.

    Returns (waves, cycles) where `waves` is a list of waves (1..K), each
    containing sorted work unit IDs, and `cycles` lists SCCs with >1 unit.
    """
    active = set(unit_ids)
    filtered_deps = {u: (deps.get(u, set()) & active) - {u} for u in active}

    sccs = tarjan_scc(unit_ids, filtered_deps)
    node_to_scc: dict[str, int] = {}
    for idx, comp in enumerate(sccs):
        for u in comp:
            node_to_scc[u] = idx

    scc_deps: dict[int, set[int]] = {i: set() for i in range(len(sccs))}
    scc_rdeps: dict[int, set[int]] = {i: set() for i in range(len(sccs))}
    for u, u_deps in filtered_deps.items():
        su = node_to_scc[u]
        for d in u_deps:
            sd = node_to_scc[d]
            if su != sd:
                scc_deps[su].add(sd)
                scc_rdeps[sd].add(su)

    indeg = {i: len(scc_deps[i]) for i in range(len(sccs))}
    level = {i: 0 for i in range(len(sccs))}
    ready = deque(sorted(i for i, d in indeg.items() if d == 0))

    while ready:
        curr = ready.popleft()
        for nxt in sorted(scc_rdeps[curr]):
            level[nxt] = max(level[nxt], level[curr] + 1)
            indeg[nxt] -= 1
            if indeg[nxt] == 0:
                ready.append(nxt)

    max_lvl = max(level.values(), default=-1)
    waves: list[list[str]] = []
    for lvl in range(max_lvl + 1):
        items: list[str] = []
        for idx, comp in enumerate(sccs):
            if level[idx] == lvl:
                items.extend(comp)
        if items:
            waves.append(sorted(items))

    cycles = [comp for comp in sccs if len(comp) > 1]
    return waves, sorted(cycles)


def build_plan(
    graph: dict[str, Any],
    entry: Path,
    workspace_root: Path,
    target: str | None,
    include_all: bool,
) -> dict[str, Any]:
    nodes: dict[str, Any] = graph.get("nodes", {})
    edges: dict[str, Any] = graph.get("edges", {})
    specs: dict[str, Any] = graph.get("specs", {})
    flows: dict[str, Any] = graph.get("flows", {})

    entry_abs = entry if entry.is_absolute() else (workspace_root / entry)
    arch_dir = entry_abs.parent
    spec_locations = find_spec_locations(arch_dir, workspace_root, set(specs.keys()))

    units, owner = identify_work_units(graph)

    # Lift edges onto work units
    all_deps: dict[str, set[str]] = defaultdict(set)
    all_rdeps: dict[str, set[str]] = defaultdict(set)
    unit_contracts: dict[str, set[str]] = defaultdict(set)
    shared_contracts: set[str] = set()

    for edge in edges.values():
        uf = owner.get(edge.get("from", ""))
        ut = owner.get(edge.get("to", ""))
        contract = edge.get("contract")
        raw_cpath = contract.get("path") if isinstance(contract, dict) else None
        cpath = resolve_contract_display(raw_cpath, arch_dir, workspace_root) if raw_cpath else None
        if cpath:
            shared_contracts.add(cpath)
        if uf and ut and uf != ut:
            all_deps[uf].add(ut)
            all_rdeps[ut].add(uf)
            if cpath:
                unit_contracts[uf].add(cpath)
                unit_contracts[ut].add(cpath)
        elif uf and cpath:
            unit_contracts[uf].add(cpath)
        elif ut and cpath:
            unit_contracts[ut].add(cpath)

    # Map specs (node & edge specs) to owning work units
    unit_specs: dict[str, list[dict[str, Any]]] = defaultdict(list)
    for sp in specs.values():
        t = sp.get("target", {})
        ttype = t.get("type")
        tid = t.get("id", "")
        if ttype == "node" and tid in owner:
            unit_specs[owner[tid]].append(sp)
        elif ttype == "edge" and tid in edges:
            e = edges[tid]
            uf = owner.get(e.get("from", ""))
            if uf:
                unit_specs[uf].append(sp)

    # Determine candidate units & flows
    if target:
        cand_units, cand_flows = select_target_units(target, graph, units, owner)
    else:
        cand_units = set(units)
        cand_flows = set(flows.keys())

    # Filter to pending work unless --all is specified
    selected_units: set[str] = set()
    for u in cand_units:
        sp_list = unit_specs.get(u, [])
        if include_all or any(is_spec_pending(sp) for sp in sp_list):
            selected_units.add(u)

    selected_flows: list[dict[str, Any]] = []
    for fid in sorted(flows.keys()):
        if target and cand_flows and fid not in cand_flows:
            continue
        fl = flows[fid]
        fl_specs = [specs[sid] for sid in fl.get("specIds", []) if sid in specs]
        has_pending = any(is_spec_pending(sp) for sp in fl_specs)
        touches_selected = any(
            owner.get(st.get("from", "")) in selected_units
            or owner.get(st.get("to", "")) in selected_units
            for st in fl.get("steps", [])
        )
        if include_all or (has_pending and (not target or touches_selected or fid in cand_flows)):
            if not target or touches_selected or fid in cand_flows:
                selected_flows.append({
                    "id": fid,
                    "name": fl.get("name", fid),
                    "summary": fl.get("summary"),
                    "specs": [
                        {
                            "id": sp["id"],
                            "title": sp.get("title", ""),
                            "status": sp.get("status", ""),
                            "verifyState": sp.get("verifyState", ""),
                            "declaredAt": spec_locations.get(sp["id"]),
                        }
                        for sp in fl_specs
                        if include_all or is_spec_pending(sp)
                    ],
                })

    waves_raw, cycles = compute_waves(sorted(selected_units), all_deps)
    cycle_members: dict[str, list[str]] = {}
    for comp in cycles:
        for u in comp:
            cycle_members[u] = comp

    # Check if greenfield (no declared source paths exist yet)
    declared_sources = []
    existing_sources = []
    for u in sorted(selected_units):
        for s in nodes.get(u, {}).get("source") or []:
            declared_sources.append(s)
            if (workspace_root / s).exists():
                existing_sources.append(s)
    is_greenfield = bool(declared_sources) and len(existing_sources) == 0

    def slice_entry(uid: str) -> dict[str, Any]:
        node = nodes[uid]
        sp_list = sorted(unit_specs.get(uid, []), key=lambda s: s["id"])
        shown_specs = sp_list if include_all else [s for s in sp_list if is_spec_pending(s)]
        return {
            "id": uid,
            "name": node.get("name", uid),
            "kind": node.get("kind", ""),
            "source": node.get("source") or [],
            "pendingSpecs": [
                {
                    "id": s["id"],
                    "title": s.get("title", ""),
                    "status": s.get("status", ""),
                    "verifyState": s.get("verifyState", ""),
                    "declaredAt": spec_locations.get(s["id"]),
                }
                for s in shown_specs
            ],
            "allSpecCount": len(sp_list),
            "dependsOn": sorted(d for d in all_deps.get(uid, set()) if d in units),
            "dependedOnBy": sorted(r for r in all_rdeps.get(uid, set()) if r in units),
            "contracts": sorted(unit_contracts.get(uid, set())),
            "inCycleWith": [m for m in cycle_members.get(uid, []) if m != uid],
            "contextCommand": f"see4spec context {uid} --hops 1 --format md",
        }

    waves_out = [
        {
            "wave": i + 1,
            "parallelEligible": len(w) >= 2,
            "slices": [slice_entry(uid) for uid in w],
        }
        for i, w in enumerate(waves_raw)
    ]

    total_pending_specs = sum(len(sl["pendingSpecs"]) for w in waves_out for sl in w["slices"])
    total_flow_specs = sum(len(fl["specs"]) for fl in selected_flows)
    max_parallel = max((len(w["slices"]) for w in waves_out), default=0)

    return {
        "entry": str(entry),
        "target": target,
        "includeAll": include_all,
        "greenfieldDetected": is_greenfield,
        "summary": {
            "totalSlices": len(selected_units),
            "waveCount": len(waves_out),
            "maxParallelSlices": max_parallel,
            "specCount": total_pending_specs,
            "flowCount": len(selected_flows),
            "flowSpecCount": total_flow_specs,
            "cycleCount": len(cycles),
        },
        "wave0": {
            "sharedContracts": sorted(shared_contracts),
            "scaffoldRequired": is_greenfield,
        },
        "waves": waves_out,
        "cycles": cycles,
        "finalWave": {
            "flows": selected_flows,
            "verifyCommand": "see4spec check --strict --check-traces",
        },
    }


def _fmt_spec_item(sp: dict[str, Any]) -> str:
    base = f"`{sp['id']}` ({sp['status']}/{sp['verifyState']})"
    if sp.get("declaredAt"):
        return f"{base} @ `{sp['declaredAt']}`"
    return base


def render_markdown(plan: dict[str, Any]) -> str:
    s = plan["summary"]
    lines = ["# See4Spec Implementation Wave Plan", ""]
    lines.append(
        f"**Scope:** `{plan['target'] or 'all pending work'}` · "
        f"**Mode:** `{'all slices' if plan['includeAll'] else 'pending specs only'}` · "
        f"**Greenfield:** `{'yes' if plan['greenfieldDetected'] else 'no'}`"
    )
    lines.append(
        f"**Totals:** {s['totalSlices']} slices across {s['waveCount']} waves "
        f"(max parallelism: {s['maxParallelSlices']}) · {s['specCount']} component/edge specs · "
        f"{s['flowCount']} flows ({s['flowSpecCount']} flow specs)"
    )
    if s["cycleCount"] > 0:
        lines.append(f"**Dependency cycles detected:** {s['cycleCount']} (co-implement or break via contract interface)")
    lines.append("")

    # Wave 0
    lines.append("## Wave 0 — Shared Contracts & Scaffold")
    if plan["wave0"]["scaffoldRequired"]:
        lines.append("- Greenfield detected: no declared `source:` files exist yet. Create minimal package/project skeleton and shared interface stubs before Wave 1.")
    else:
        lines.append("- Existing codebase detected: skip greenfield scaffolding.")
    if plan["wave0"]["sharedContracts"]:
        lines.append("- Shared contracts to review before Wave 1:")
        for cp in plan["wave0"]["sharedContracts"]:
            lines.append(f"  - `{cp}`")
    else:
        lines.append("- Shared contracts: *(none declared on edges)*")
    lines.append("")

    # Wave 1..K
    if not plan["waves"]:
        lines.append("No pending component slices found. Pass `--all` to plan across accepted/traced slices.")
        lines.append("")
    for w in plan["waves"]:
        count = len(w["slices"])
        if w["parallelEligible"]:
            lines.append(f"## Wave {w['wave']} ({count} independent slices — FAN OUT IN PARALLEL)")
        else:
            lines.append(f"## Wave {w['wave']} (1 slice — isolated worker)")
        lines.append("")
        for sl in w["slices"]:
            lines.append(f"### `{sl['id']}` — {sl['name']}")
            src = ", ".join(f"`{p}`" for p in sl["source"]) if sl["source"] else "*(none declared)*"
            lines.append(f"- **Edit Fence (`source:`):** {src}")
            if sl["pendingSpecs"]:
                spec_str = ", ".join(_fmt_spec_item(sp) for sp in sl["pendingSpecs"])
                lines.append(f"- **Specs:** {spec_str}")
            if sl["dependsOn"]:
                lines.append(f"- **Depends on (1-hop):** {', '.join(f'`{d}`' for d in sl['dependsOn'])}")
            if sl["dependedOnBy"]:
                lines.append(f"- **Callers (1-hop):** {', '.join(f'`{r}`' for r in sl['dependedOnBy'])}")
            if sl["contracts"]:
                lines.append(f"- **Contracts:** {', '.join(f'`{c}`' for c in sl['contracts'])}")
            if sl["inCycleWith"]:
                lines.append(f"- **Cycle group with:** {', '.join(f'`{m}`' for m in sl['inCycleWith'])}")
            lines.append(f"- **Context command:** `{sl['contextCommand']}`")
            lines.append("")

    # Final Wave
    lines.append("## Final Wave — End-to-End Flows & Full Verification")
    if plan["finalWave"]["flows"]:
        for fl in plan["finalWave"]["flows"]:
            sp_txt = ""
            if fl["specs"]:
                sp_txt = " — " + ", ".join(_fmt_spec_item(sp) for sp in fl["specs"])
            lines.append(f"- Flow **`{fl['id']}`** ({fl['name']}){sp_txt}")
    else:
        lines.append("- Flows: *(no pending flow specs)*")
    lines.append(f"- Verify: `{plan['finalWave']['verifyCommand']}`")
    lines.append("")
    return "\n".join(lines)


def main() -> None:
    parser = argparse.ArgumentParser(
        description="Compute topological implementation waves from a See4Spec architecture model."
    )
    parser.add_argument("--entry", default="arch/index.yaml", help="Path to root arch YAML (default: arch/index.yaml)")
    parser.add_argument("--see4spec-bin", default="see4spec", help="Path or name of see4spec binary (default: see4spec)")
    parser.add_argument("--target", default=None, help="Optional node ID, spec ID, or flow ID to restrict the plan")
    parser.add_argument("--all", action="store_true", dest="include_all", help="Include already accepted/traced slices")
    parser.add_argument("--format", choices=["md", "json"], default="md", help="Output format (default: md)")
    args = parser.parse_args()

    entry = Path(args.entry)
    workspace_root = Path.cwd()
    with tempfile.TemporaryDirectory(prefix="see4spec-plan-") as tmp:
        graph = run_build(args.see4spec_bin, entry, Path(tmp))

    plan = build_plan(graph, entry, workspace_root, args.target, args.include_all)
    if args.format == "json":
        print(json.dumps(plan, indent=2))
    else:
        print(render_markdown(plan))


if __name__ == "__main__":
    main()
