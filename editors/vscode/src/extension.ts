import * as fs from "node:fs";
import * as path from "node:path";
import * as vscode from "vscode";
import {
  LanguageClient,
  LanguageClientOptions,
  ServerOptions,
  TransportKind,
} from "vscode-languageclient/node";

let client: LanguageClient | undefined;
let statusBarItem: vscode.StatusBarItem | undefined;
let statusRefreshTimer: NodeJS.Timeout | undefined;

interface See4SpecSettings {
  strict: boolean;
  checkTraces: boolean;
  warnUnimportedFiles: boolean;
  warnUntracedAccepted: boolean;
  codeLens: boolean;
  inlayHints: boolean;
  codeAnnotations: boolean;
  results: string[];
}

interface See4SpecVerificationRollup {
  total: number;
  passed: number;
  failed: number;
  skipped: number;
  linked: number;
  untraced: number;
}

interface See4SpecStatus {
  loaded: boolean;
  nodes: number;
  edges: number;
  flows: number;
  specs: See4SpecVerificationRollup;
  danglingTraces: number;
  errors: number;
  warnings: number;
}

function readSettings(folder: vscode.WorkspaceFolder): See4SpecSettings {
  const cfg = vscode.workspace.getConfiguration("see4spec");
  const results = cfg
    .get<string[]>("results", [])
    .map((r) => (path.isAbsolute(r) ? r : path.join(folder.uri.fsPath, r)));

  return {
    strict: cfg.get<boolean>("strict", false),
    checkTraces: cfg.get<boolean>("checkTraces", true),
    warnUnimportedFiles: cfg.get<boolean>("warnUnimportedFiles", true),
    warnUntracedAccepted: cfg.get<boolean>("warnUntracedAccepted", true),
    codeLens: cfg.get<boolean>("codeLens", true),
    inlayHints: cfg.get<boolean>("inlayHints", true),
    codeAnnotations: cfg.get<boolean>("codeAnnotations", true),
    results,
  };
}

function resolveBinaryAndEntry():
  | { folder: vscode.WorkspaceFolder; binary: string; entryPath: string; relEntry: string }
  | undefined {
  const folder = vscode.workspace.workspaceFolders?.[0];
  if (!folder) return undefined;
  const cfg = vscode.workspace.getConfiguration("see4spec");
  const binary = cfg.get<string>("binaryPath", "see4spec").trim() || "see4spec";
  const relEntry = cfg.get<string>("entry", "arch/index.yaml");
  const entryPath = path.isAbsolute(relEntry)
    ? relEntry
    : path.join(folder.uri.fsPath, relEntry);
  return { folder, binary, entryPath, relEntry };
}

function buildArgs(
  entryPath: string,
  results: string[],
  strict: boolean,
): string[] {
  const args = ["lsp", "--entry", entryPath];
  if (strict) {
    args.push("--strict");
  }
  for (const r of results) {
    if (r.trim().length > 0) {
      args.push("--results", r);
    }
  }
  return args;
}

function resolveArchGlob(relEntry: string): string {
  const posixEntry = relEntry.replace(/\\/g, "/");
  const dir = path.posix.dirname(posixEntry).replace(/^\.\//, "");
  if (!dir || dir === ".") {
    return "**/*.{yaml,yml}";
  }
  return `**/${dir}/**/*.{yaml,yml}`;
}

function shellQuote(arg: string): string {
  if (/^[A-Za-z0-9_./:-]+$/.test(arg)) {
    return arg;
  }
  return `"${arg.replace(/"/g, '\\"')}"`;
}

function getOrCreateTerminal(name: string): vscode.Terminal {
  const existing = vscode.window.terminals.find((t) => t.name === name);
  return existing ?? vscode.window.createTerminal(name);
}

async function refreshStatusBar(): Promise<void> {
  if (!statusBarItem) return;
  const show = vscode.workspace
    .getConfiguration("see4spec")
    .get<boolean>("statusBar", true);
  if (!show || !client) {
    statusBarItem.hide();
    return;
  }

  try {
    const status = await client.sendRequest<See4SpecStatus>("see4spec/status");
    const totalSpecs = status.specs.total;
    const traced = Math.max(0, totalSpecs - status.specs.untraced);

    if (status.errors > 0 || status.danglingTraces > 0) {
      statusBarItem.text = `$(error) See4Spec: ${status.errors} err · ${traced}/${totalSpecs} traced`;
      statusBarItem.backgroundColor = new vscode.ThemeColor(
        "statusBarItem.errorBackground",
      );
    } else if (status.warnings > 0) {
      statusBarItem.text = `$(warning) See4Spec: ${traced}/${totalSpecs} traced (${status.warnings} warn)`;
      statusBarItem.backgroundColor = new vscode.ThemeColor(
        "statusBarItem.warningBackground",
      );
    } else {
      statusBarItem.text = `$(circuit-board) See4Spec: ${traced}/${totalSpecs} traced`;
      statusBarItem.backgroundColor = undefined;
    }

    const md = new vscode.MarkdownString(
      [
        `**See4Spec Architecture Status** (${status.loaded ? "valid" : "parse error"})`,
        "",
        `- **Graph:** ${status.nodes} nodes · ${status.edges} edges · ${status.flows} flows`,
        `- **Specs:** ${totalSpecs} total (${status.specs.passed} passed, ${status.specs.failed} failed, ${status.specs.linked} linked, ${status.specs.skipped} skipped, ${status.specs.untraced} untraced)`,
        `- **Diagnostics:** ${status.errors} errors · ${status.warnings} warnings · ${status.danglingTraces} dangling traces`,
        "",
        "_Click to open See4Spec quick menu._",
      ].join("\n"),
    );
    statusBarItem.tooltip = md;
    statusBarItem.show();
  } catch {
    statusBarItem.hide();
  }
}

function scheduleStatusRefresh(): void {
  if (statusRefreshTimer) {
    clearTimeout(statusRefreshTimer);
  }
  statusRefreshTimer = setTimeout(() => {
    void refreshStatusBar();
  }, 150);
}

async function startLanguageServer(
  context: vscode.ExtensionContext,
): Promise<void> {
  const resolved = resolveBinaryAndEntry();
  if (!resolved) return;
  const { folder, binary, entryPath, relEntry } = resolved;

  if (!fs.existsSync(entryPath)) {
    statusBarItem?.hide();
    return;
  }

  const settings = readSettings(folder);
  const args = buildArgs(entryPath, settings.results, settings.strict);
  const archYamlGlob = resolveArchGlob(relEntry);

  const serverOptions: ServerOptions = {
    run: {
      command: binary,
      args,
      transport: TransportKind.stdio,
      options: { cwd: folder.uri.fsPath },
    },
    debug: {
      command: binary,
      args,
      transport: TransportKind.stdio,
      options: { cwd: folder.uri.fsPath },
    },
  };

  const clientOptions: LanguageClientOptions = {
    documentSelector: [
      { scheme: "file", language: "yaml", pattern: archYamlGlob },
      { scheme: "file", language: "rust" },
      { scheme: "file", language: "typescript" },
      { scheme: "file", language: "typescriptreact" },
      { scheme: "file", language: "javascript" },
      { scheme: "file", language: "javascriptreact" },
      { scheme: "file", language: "python" },
      { scheme: "file", language: "go" },
    ],
    initializationOptions: settings,
    synchronize: {
      configurationSection: "see4spec",
      fileEvents: vscode.workspace.createFileSystemWatcher(
        "**/*.{yaml,yml,md,rs,ts,tsx,js,jsx,py,go}",
      ),
    },
  };

  client = new LanguageClient(
    "see4spec",
    "See4Spec Language Server",
    serverOptions,
    clientOptions,
  );

  context.subscriptions.push(client);
  try {
    await client.start();
    await refreshStatusBar();
  } catch (err) {
    void vscode.window.showErrorMessage(
      `Failed to start \`${binary} lsp\`. Ensure \`see4spec\` is on your PATH or configure \`see4spec.binaryPath\`. (${String(err)})`,
    );
  }
}

async function restartLanguageServer(
  context: vscode.ExtensionContext,
): Promise<void> {
  if (client) {
    await client.stop();
    client = undefined;
  }
  await startLanguageServer(context);
}

export async function activate(
  context: vscode.ExtensionContext,
): Promise<void> {
  statusBarItem = vscode.window.createStatusBarItem(
    vscode.StatusBarAlignment.Left,
    100,
  );
  statusBarItem.command = "see4spec.showQuickMenu";
  context.subscriptions.push(statusBarItem);

  await startLanguageServer(context);

  const restartCmd = vscode.commands.registerCommand(
    "see4spec.restartServer",
    async () => {
      await restartLanguageServer(context);
      void vscode.window.showInformationMessage(
        "See4Spec Language Server restarted.",
      );
    },
  );
  context.subscriptions.push(restartCmd);

  const openAtLocation = async (
    uriStr: string,
    line0: number,
    char0 = 0,
  ): Promise<void> => {
    if (!uriStr) return;
    const uri = vscode.Uri.parse(uriStr);
    const doc = await vscode.workspace.openTextDocument(uri);
    const pos = new vscode.Position(Math.max(0, line0), Math.max(0, char0));
    await vscode.window.showTextDocument(doc, {
      selection: new vscode.Range(pos, pos),
    });
  };

  const openTestCmd = vscode.commands.registerCommand(
    "see4spec.openTestLocation",
    openAtLocation,
  );
  context.subscriptions.push(openTestCmd);

  const openLocationCmd = vscode.commands.registerCommand(
    "see4spec.openLocation",
    openAtLocation,
  );
  context.subscriptions.push(openLocationCmd);

  const showRefsCmd = vscode.commands.registerCommand(
    "see4spec.showReferences",
    async (
      uriStr: string,
      line0: number,
      char0: number,
      locs: Array<{ uri: string; line: number; character: number }>,
    ) => {
      if (!uriStr || !Array.isArray(locs)) return;
      const uri = vscode.Uri.parse(uriStr);
      const pos = new vscode.Position(Math.max(0, line0), Math.max(0, char0));
      const vscodeLocs = locs.map((l) => {
        const p = new vscode.Position(
          Math.max(0, l.line),
          Math.max(0, l.character),
        );
        return new vscode.Location(vscode.Uri.parse(l.uri), p);
      });
      await vscode.commands.executeCommand(
        "editor.action.showReferences",
        uri,
        pos,
        vscodeLocs,
      );
    },
  );
  context.subscriptions.push(showRefsCmd);

  const openEntryCmd = vscode.commands.registerCommand(
    "see4spec.openEntry",
    async () => {
      const resolved = resolveBinaryAndEntry();
      if (!resolved) return;
      if (!fs.existsSync(resolved.entryPath)) {
        void vscode.window.showWarningMessage(
          `See4Spec entrypoint not found: ${resolved.entryPath}`,
        );
        return;
      }
      const doc = await vscode.workspace.openTextDocument(
        vscode.Uri.file(resolved.entryPath),
      );
      await vscode.window.showTextDocument(doc);
    },
  );
  context.subscriptions.push(openEntryCmd);

  const runCheckCmd = vscode.commands.registerCommand(
    "see4spec.runCheck",
    () => {
      const resolved = resolveBinaryAndEntry();
      if (!resolved) return;
      const term = getOrCreateTerminal("See4Spec");
      term.show(true);
      term.sendText(
        `${shellQuote(resolved.binary)} check --entry ${shellQuote(resolved.entryPath)} --strict --check-traces`,
      );
    },
  );
  context.subscriptions.push(runCheckCmd);

  const openPreviewCmd = vscode.commands.registerCommand(
    "see4spec.openPreview",
    () => {
      const resolved = resolveBinaryAndEntry();
      if (!resolved) return;
      const term = getOrCreateTerminal("See4Spec Preview");
      term.show(true);
      term.sendText(
        `${shellQuote(resolved.binary)} serve --entry ${shellQuote(resolved.entryPath)}`,
      );
    },
  );
  context.subscriptions.push(openPreviewCmd);

  const quickMenuCmd = vscode.commands.registerCommand(
    "see4spec.showQuickMenu",
    async () => {
      const pick = await vscode.window.showQuickPick(
        [
          {
            label: "$(file-code) Open Architecture Entrypoint",
            description: "Open arch/index.yaml",
            command: "see4spec.openEntry",
          },
          {
            label: "$(check-all) Run Strict Architecture Check",
            description: "see4spec check --strict --check-traces",
            command: "see4spec.runCheck",
          },
          {
            label: "$(globe) Start Live Architecture Preview",
            description: "see4spec serve",
            command: "see4spec.openPreview",
          },
          {
            label: "$(sync) Refresh Status",
            description: "Re-query live architecture & spec counts",
            command: "_refreshStatus",
          },
          {
            label: "$(debug-restart) Restart Language Server",
            description: "Restart `see4spec lsp`",
            command: "see4spec.restartServer",
          },
        ],
        { placeHolder: "See4Spec Architecture Actions" },
      );
      if (!pick) return;
      if (pick.command === "_refreshStatus") {
        await refreshStatusBar();
      } else {
        await vscode.commands.executeCommand(pick.command);
      }
    },
  );
  context.subscriptions.push(quickMenuCmd);

  const diagDisposable = vscode.languages.onDidChangeDiagnostics(() => {
    scheduleStatusRefresh();
  });
  context.subscriptions.push(diagDisposable);

  const saveDisposable = vscode.workspace.onDidSaveTextDocument(() => {
    scheduleStatusRefresh();
  });
  context.subscriptions.push(saveDisposable);

  const cfgDisposable = vscode.workspace.onDidChangeConfiguration(async (e) => {
    if (!e.affectsConfiguration("see4spec")) return;
    if (
      e.affectsConfiguration("see4spec.binaryPath") ||
      e.affectsConfiguration("see4spec.entry")
    ) {
      await restartLanguageServer(context);
      return;
    }
    const folder = vscode.workspace.workspaceFolders?.[0];
    if (client && folder) {
      await client.sendNotification("workspace/didChangeConfiguration", {
        settings: { see4spec: readSettings(folder) },
      });
    }
    await refreshStatusBar();
  });
  context.subscriptions.push(cfgDisposable);
}

export async function deactivate(): Promise<void> {
  if (statusRefreshTimer) {
    clearTimeout(statusRefreshTimer);
    statusRefreshTimer = undefined;
  }
  if (client) {
    await client.stop();
    client = undefined;
  }
}
