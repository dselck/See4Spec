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

function buildArgs(entryPath: string, results: string[]): string[] {
  const args = ["lsp", "--entry", entryPath];
  for (const r of results) {
    if (r.trim().length > 0) {
      args.push("--results", r);
    }
  }
  return args;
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

  const results = cfg
    .get<string[]>("results", [])
    .map((r) => (path.isAbsolute(r) ? r : path.join(folder.uri.fsPath, r)));

  const args = buildArgs(entryPath, results);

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
      { scheme: "file", language: "yaml", pattern: "**/*.yaml" },
      { scheme: "file", language: "yaml", pattern: "**/*.yml" },
    ],
    synchronize: {
      fileEvents: vscode.workspace.createFileSystemWatcher(
        "**/{arch/**,src/**,tests/**}",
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

export async function activate(
  context: vscode.ExtensionContext,
): Promise<void> {
  await startLanguageServer(context);

  const restartCmd = vscode.commands.registerCommand(
    "see4spec.restartServer",
    async () => {
      if (client) {
        await client.stop();
        client = undefined;
      }
      await startLanguageServer(context);
      void vscode.window.showInformationMessage(
        "See4Spec Language Server restarted.",
      );
    },
  );
  context.subscriptions.push(restartCmd);
}

export async function deactivate(): Promise<void> {
  if (client) {
    await client.stop();
    client = undefined;
  }
}
