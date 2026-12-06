# LSP Protocol & Code Bridge Specifications

## Diagnostics and Fixes

Publishes live precision diagnostics on unsaved YAML and source buffers (`E000`–`E006`, `W001`–`W005`, `T001`, `I001`) and resolves them cleanly as edits fix the underlying errors.

- Emits full-token diagnostic ranges with structured quick-fix payloads
- Clears stale file diagnostics as soon as overlays become valid
- Synchronizes workspace settings dynamically over `workspace/didChangeConfiguration`

#### Scenario: Live authoring diagnostic and quick-fix lifecycle
- **GIVEN** an open architecture YAML workspace and source roots connected over stdio LSP
- **WHEN** the editor submits unsaved `didChange` overlays with schema/trace errors followed by fixes
- **THEN** publishes targeted `textDocument/publishDiagnostics` notifications and offers valid `codeAction` fixes
- **AND** clears published diagnostics once the errors are resolved

## Code Spec Bridge

Bridges architecture YAML definitions and source code `@spec` / `@spec-def` comments across Rust, TypeScript, Python, and Go using Tree-sitter AST comment queries.

#### Scenario: Bidirectional code and YAML navigation
- **GIVEN** `@spec` and `@spec-def` annotations inside source files
- **WHEN** the IDE requests definition, references, completion, hover, CodeLens, inlay hints, or rename
- **THEN** resolves live targets across both YAML and source overlays without matching string literals
