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

async function startLanguageServer(
  context: vscode.ExtensionContext,
): Promise<void> {
  const folder = vscode.workspace.workspaceFolders?.[0];
  if (!folder) return;

  const cfg = vscode.workspace.getConfiguration("see4spec");
  const binary = cfg.get<string>("binaryPath", "see4spec").trim() || "see4spec";
  const relEntry = cfg.get<string>("entry", "arch/index.yaml");
  const entryPath = path.isAbsolute(relEntry)
    ? relEntry
    : path.join(folder.uri.fsPath, relEntry);

  if (!fs.existsSync(entryPath)) {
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
  });
  context.subscriptions.push(cfgDisposable);
}

export async function deactivate(): Promise<void> {
  if (client) {
    await client.stop();
    client = undefined;
  }
}
