import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";

const EXT_DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

describe("VS Code extension manifest and snippets", () => {
  // @spec VSC-EXT-01
  it("declares valid commands, settings, activationEvents, and snippet files", () => {
    const pkg = JSON.parse(
      fs.readFileSync(path.join(EXT_DIR, "package.json"), "utf8"),
    );

    assert.equal(pkg.name, "see4spec-vscode");
    assert.equal(pkg.publisher, "see4spec");
    assert.equal(pkg.main, "./out/extension.js");
    assert.equal(pkg.icon, "icon.png");
    assert.ok(pkg.activationEvents.includes("workspaceContains:**/arch/index.yaml"));

    const iconBuf = fs.readFileSync(path.join(EXT_DIR, "icon.png"));
    assert.deepEqual(
      [...iconBuf.subarray(0, 8)],
      [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a],
      "editors/vscode/icon.png must be a valid PNG",
    );
    assert.ok(
      fs.existsSync(path.join(EXT_DIR, "CHANGELOG.md")),
      "editors/vscode/CHANGELOG.md must exist",
    );

    const commandIds = new Set(pkg.contributes.commands.map((c) => c.command));
    for (const req of [
      "see4spec.restartServer",
      "see4spec.showQuickMenu",
      "see4spec.openEntry",
      "see4spec.runCheck",
      "see4spec.openPreview",
    ]) {
      assert.ok(commandIds.has(req), `Missing command ${req}`);
    }

    const props = pkg.contributes.configuration.properties;
    for (const key of [
      "see4spec.binaryPath",
      "see4spec.entry",
      "see4spec.results",
      "see4spec.strict",
      "see4spec.checkTraces",
      "see4spec.warnUnimportedFiles",
      "see4spec.warnUntracedAccepted",
      "see4spec.codeLens",
      "see4spec.inlayHints",
      "see4spec.codeAnnotations",
      "see4spec.statusBar",
    ]) {
      assert.ok(key in props, `Missing configuration property ${key}`);
    }

    const snippetLangs = new Set(pkg.contributes.snippets.map((s) => s.language));
    for (const lang of ["yaml", "rust", "typescript", "python", "go"]) {
      assert.ok(snippetLangs.has(lang), `Missing snippet registration for ${lang}`);
    }

    const yamlSnippets = JSON.parse(
      fs.readFileSync(path.join(EXT_DIR, "snippets/see4spec-yaml.json"), "utf8"),
    );
    const yamlPrefixes = new Set(Object.values(yamlSnippets).map((v) => v.prefix));
    for (const p of ["c4-index", "c4-system", "c4-container", "c4-component", "c4-spec", "c4-flow"]) {
      assert.ok(yamlPrefixes.has(p), `Missing YAML snippet ${p}`);
    }

    const codeSnippets = JSON.parse(
      fs.readFileSync(path.join(EXT_DIR, "snippets/see4spec-code.json"), "utf8"),
    );
    const codePrefixes = new Set(Object.values(codeSnippets).map((v) => v.prefix));
    assert.ok(codePrefixes.has("@spec"));
    assert.ok(codePrefixes.has("@spec-def"));
  });
});
