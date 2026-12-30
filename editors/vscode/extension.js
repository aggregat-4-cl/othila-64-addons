'use strict';

const vscode = require('vscode');
const cp = require('child_process');
const fs = require('fs');
const path = require('path');

const LANGUAGE_ID = 'othila64';
const SELECTOR = { language: LANGUAGE_ID };

function serverLanguageId(document) {
  const ext = path.extname(document.uri.fsPath || document.fileName).toLowerCase();
  if (ext === '.hisa' || ext === '.himg') return 'hisa';
  if (ext === '.qprf' || ext === '.qdrv') return 'qprf';
  return 'othila';
}

function workspaceRelativeServer(folder) {
  if (!folder) return null;
  const suffix = process.platform === 'win32' ? '.exe' : '';
  const candidate = path.join(folder.uri.fsPath, 'bin', 'hipatia-lsp' + suffix);
  return fs.existsSync(candidate) ? candidate : null;
}

class HipatiaClient {
  constructor(context, output) {
    this.context = context;
    this.output = output;
    this.proc = null;
    this.buffer = Buffer.alloc(0);
    this.nextId = 1;
    this.pending = new Map();
    this.ready = false;
    this.stopping = false;
    this.documents = new Map();
    this.diagnostics = vscode.languages.createDiagnosticCollection('hipatia-lsp');
    this.disposables = [];
    this.restarting = Promise.resolve();
  }

  trace() {
    return vscode.workspace.getConfiguration('othila64').get('trace.server', 'off');
  }

  resolveBinary() {
    const configured = String(
      vscode.workspace.getConfiguration('othila64').get('serverPath', 'hipatia-lsp') || 'hipatia-lsp'
    ).trim();
    if (path.isAbsolute(configured) || configured.includes(path.sep) || configured.includes('/')) {
      return configured;
    }
    const folders = vscode.workspace.workspaceFolders || [];
    for (const folder of folders) {
      const local = workspaceRelativeServer(folder);
      if (local) return local;
    }
    return configured;
  }

  start() {
    this.stop();
    this.stopping = false;
    this.ready = false;
    this.buffer = Buffer.alloc(0);
    this.pending.clear();
    const binary = this.resolveBinary();
    const folders = vscode.workspace.workspaceFolders || [];
    const cwd = folders.length ? folders[0].uri.fsPath : vscode.workspace.rootPath || process.cwd();
    this.output.appendLine(`[hipatia-lsp] spawning ${binary} (cwd: ${cwd})`);

    try {
      this.proc = cp.spawn(binary, [], { cwd, stdio: ['pipe', 'pipe', 'pipe'] });
    } catch (err) {
      this.reportFailure(err);
      return;
    }

    this.proc.on('error', (err) => this.reportFailure(err));
    this.proc.on('exit', (code, signal) => {
      const wasStopping = this.stopping;
      this.ready = false;
      this.proc = null;
      this.rejectPending(new Error(`hipatia-lsp exited (code=${code}, signal=${signal || 'none'})`));
      this.output.appendLine(`[hipatia-lsp] exit code=${code} signal=${signal || 'none'}`);
      if (!wasStopping) {
        vscode.window.showWarningMessage(
          'Othila 64: hipatia-lsp stopped unexpectedly. Run "Othila 64: Restart Hipatia LSP" after checking the binary.'
        );
      }
    });
    this.proc.stderr.on('data', (chunk) => {
      const text = chunk.toString('utf8').trim();
      if (text) this.output.appendLine(`[hipatia-lsp stderr] ${text}`);
    });
    this.proc.stdout.on('data', (chunk) => this.onData(chunk));

    const rootUri = folders.length ? folders[0].uri.toString() : null;
    this.request('initialize', {
      processId: process.pid,
      rootUri,
      workspaceFolders: folders.map((f) => ({ uri: f.uri.toString(), name: f.name })),
      capabilities: {
        textDocument: {
          synchronization: { dynamicRegistration: false, willSave: false },
          completion: {
            dynamicRegistration: false,
            completionItem: { snippetSupport: false, documentationFormat: ['markdown', 'plaintext'] }
          },
          hover: { dynamicRegistration: false, contentFormat: ['markdown', 'plaintext'] },
          publishDiagnostics: { relatedInformation: false }
        },
        workspace: { configuration: false, workspaceFolders: true }
      }
    }).then(() => {
      if (!this.proc || this.stopping) return;
      this.ready = true;
      this.notify('initialized', {});
      for (const document of vscode.workspace.textDocuments) {
        if (document.languageId === LANGUAGE_ID) this.didOpen(document);
      }
    }).catch((err) => this.reportFailure(err));
  }

  stop() {
    this.stopping = true;
    this.rejectPending(new Error('hipatia-lsp stopped'));
    if (!this.proc) return;
    const proc = this.proc;
    try {
      this.notify('shutdown', null);
      this.notify('exit', null);
    } catch (_) {
      // The process may already be closing.
    }
    const timer = setTimeout(() => {
      try { proc.kill(); } catch (_) { /* already gone */ }
    }, 600);
    if (timer.unref) timer.unref();
    this.proc = null;
    this.ready = false;
    this.documents.clear();
  }

  reportFailure(err) {
    const message = err && err.message ? err.message : String(err);
    this.output.appendLine(`[hipatia-lsp error] ${message}`);
    vscode.window.showWarningMessage(
      `Othila 64: no se pudo iniciar hipatia-lsp (${message}). Configura "othila64.serverPath" o coloca el binario en ./bin/.`
    );
  }

  send(payload) {
    if (!this.proc || !this.proc.stdin || this.proc.stdin.destroyed) return;
    const body = Buffer.from(JSON.stringify(payload), 'utf8');
    const header = Buffer.from(`Content-Length: ${body.length}\r\n\r\n`, 'ascii');
    if (this.trace() !== 'off') this.output.appendLine(`[to server] ${JSON.stringify(payload)}`);
    this.proc.stdin.write(Buffer.concat([header, body]));
  }

  notify(method, params) {
    const message = { jsonrpc: '2.0', method };
    if (params !== undefined) message.params = params;
    this.send(message);
  }

  request(method, params) {
    return new Promise((resolve, reject) => {
      const id = this.nextId++;
      this.pending.set(id, { resolve, reject, method });
      this.send({ jsonrpc: '2.0', id, method, params });
    });
  }

  respond(id, result) {
    this.send({ jsonrpc: '2.0', id, result });
  }

  rejectPending(err) {
    for (const entry of this.pending.values()) entry.reject(err);
    this.pending.clear();
  }

  onData(chunk) {
    this.buffer = Buffer.concat([this.buffer, chunk]);
    for (;;) {
      const headerEnd = this.buffer.indexOf('\r\n\r\n');
      if (headerEnd < 0) return;
      const header = this.buffer.slice(0, headerEnd).toString('ascii');
      const match = /Content-Length:\s*(\d+)/i.exec(header);
      if (!match) {
        this.buffer = this.buffer.slice(headerEnd + 4);
        continue;
      }
      const length = Number(match[1]);
      const total = headerEnd + 4 + length;
      if (this.buffer.length < total) return;
      const body = this.buffer.slice(headerEnd + 4, total).toString('utf8');
      this.buffer = this.buffer.slice(total);
      let message;
      try {
        message = JSON.parse(body);
      } catch (err) {
        this.output.appendLine(`[hipatia-lsp invalid json] ${err.message}`);
        continue;
      }
      this.handleMessage(message);
    }
  }

  handleMessage(message) {
    if (this.trace() !== 'off') this.output.appendLine(`[from server] ${JSON.stringify(message)}`);
    if (typeof message.id !== 'undefined' && !message.method) {
      const entry = this.pending.get(message.id);
      if (!entry) return;
      this.pending.delete(message.id);
      if (message.error) entry.reject(new Error(message.error.message || entry.method));
      else entry.resolve(message.result);
      return;
    }
    if (typeof message.id !== 'undefined' && message.method) {
      if (message.method === 'workspace/configuration') this.respond(message.id, []);
      else if (message.method === 'workspace/workspaceFolders') {
        this.respond(message.id, (vscode.workspace.workspaceFolders || []).map((f) => ({
          uri: f.uri.toString(), name: f.name
        })));
      } else this.respond(message.id, null);
      return;
    }
    if (message.method === 'textDocument/publishDiagnostics') {
      this.publishDiagnostics(message.params || {});
    } else if (message.method === 'window/logMessage') {
      this.output.appendLine(`[server] ${(message.params && message.params.message) || ''}`);
    }
  }

  publishDiagnostics(params) {
    if (!params.uri) return;
    const uri = vscode.Uri.parse(params.uri);
    const items = (params.diagnostics || []).map((d) => {
      const start = new vscode.Position(d.range.start.line, d.range.start.character);
      const end = new vscode.Position(d.range.end.line, d.range.end.character);
      const severityMap = {
        1: vscode.DiagnosticSeverity.Error,
        2: vscode.DiagnosticSeverity.Warning,
        3: vscode.DiagnosticSeverity.Information,
        4: vscode.DiagnosticSeverity.Hint
      };
      const diag = new vscode.Diagnostic(new vscode.Range(start, end), d.message || '', severityMap[d.severity] || vscode.DiagnosticSeverity.Error);
      diag.source = d.source || 'hipatia-lsp';
      if (d.code !== undefined) diag.code = d.code;
      return diag;
    });
    this.diagnostics.set(uri, items);
  }

  documentFor(uri) {
    return vscode.workspace.textDocuments.find((d) => d.uri.toString() === uri.toString());
  }

  didOpen(document) {
    if (!this.ready) return;
    const key = document.uri.toString();
    if (this.documents.has(key)) return;
    this.documents.set(key, document.version);
    this.notify('textDocument/didOpen', {
      textDocument: {
        uri: key,
        languageId: serverLanguageId(document),
        version: document.version,
        text: document.getText()
      }
    });
  }

  didChange(event) {
    if (!this.ready) return;
    const document = event.document;
    if (document.languageId !== LANGUAGE_ID) return;
    const key = document.uri.toString();
    if (!this.documents.has(key)) {
      this.didOpen(document);
      return;
    }
    this.documents.set(key, document.version);
    this.notify('textDocument/didChange', {
      textDocument: { uri: key, version: document.version },
      contentChanges: [{ text: document.getText() }]
    });
  }

  didClose(document) {
    const key = document.uri.toString();
    if (!this.documents.has(key)) return;
    this.documents.delete(key);
    this.notify('textDocument/didClose', { textDocument: { uri: key } });
    this.diagnostics.delete(document.uri);
  }

  async completion(document, position) {
    await this.ensureReady();
    const result = await this.request('textDocument/completion', {
      textDocument: { uri: document.uri.toString() },
      position: { line: position.line, character: position.character }
    });
    const rawItems = Array.isArray(result) ? result : (result && result.items) || [];
    return rawItems.map((item) => {
      const completion = new vscode.CompletionItem(item.label, this.completionKind(item.kind));
      if (item.detail) completion.detail = item.detail;
      if (item.documentation) {
        completion.documentation = typeof item.documentation === 'string'
          ? item.documentation
          : new vscode.MarkdownString(item.documentation.value || '');
      }
      if (item.insertText) completion.insertText = item.insertText;
      if (item.sortText) completion.sortText = item.sortText;
      return completion;
    });
  }

  completionKind(kind) {
    const map = {
      2: vscode.CompletionItemKind.Method,
      3: vscode.CompletionItemKind.Function,
      5: vscode.CompletionItemKind.Field,
      6: vscode.CompletionItemKind.Variable,
      9: vscode.CompletionItemKind.Module,
      14: vscode.CompletionItemKind.Keyword,
      21: vscode.CompletionItemKind.Constant,
      22: vscode.CompletionItemKind.Struct
    };
    return map[kind] || vscode.CompletionItemKind.Text;
  }

  async hover(document, position) {
    await this.ensureReady();
    const result = await this.request('textDocument/hover', {
      textDocument: { uri: document.uri.toString() },
      position: { line: position.line, character: position.character }
    });
    if (!result || !result.contents) return null;
    const contents = result.contents;
    const markdown = typeof contents === 'string'
      ? contents
      : Array.isArray(contents)
        ? contents.map((part) => (typeof part === 'string' ? part : part.value || '')).join('\n\n')
        : contents.value || '';
    if (!markdown) return null;
    let range;
    if (result.range) {
      range = new vscode.Range(
        new vscode.Position(result.range.start.line, result.range.start.character),
        new vscode.Position(result.range.end.line, result.range.end.character)
      );
    }
    return new vscode.Hover(new vscode.MarkdownString(markdown), range);
  }

  async ensureReady() {
    if (this.ready) return;
    await new Promise((resolve) => setTimeout(resolve, 80));
    if (!this.ready) throw new Error('hipatia-lsp is not ready');
  }

  register() {
    this.disposables.push(
      vscode.workspace.onDidOpenTextDocument((doc) => {
        if (doc.languageId === LANGUAGE_ID) this.didOpen(doc);
      }),
      vscode.workspace.onDidChangeTextDocument((event) => this.didChange(event)),
      vscode.workspace.onDidCloseTextDocument((doc) => this.didClose(doc)),
      vscode.languages.registerCompletionItemProvider(SELECTOR, {
        provideCompletionItems: (doc, pos) => this.completion(doc, pos).catch(() => [])
      }, ':', '.', '_'),
      vscode.languages.registerHoverProvider(SELECTOR, {
        provideHover: (doc, pos) => this.hover(doc, pos).catch(() => null)
      }),
      vscode.commands.registerCommand('othila64.restartLanguageServer', () => this.restart())
    );
    this.context.subscriptions.push(...this.disposables, this.diagnostics);
  }

  async restart() {
    this.output.appendLine('[hipatia-lsp] restart requested');
    this.start();
    this.restarting = Promise.resolve();
    return this.restarting;
  }

  dispose() {
    this.stopping = true;
    if (this.proc) {
      try { this.notify('shutdown', null); this.notify('exit', null); } catch (_) { /* noop */ }
      try { this.proc.kill(); } catch (_) { /* noop */ }
    }
    this.rejectPending(new Error('extension deactivated'));
    this.diagnostics.dispose();
    for (const disposable of this.disposables) {
      try { disposable.dispose(); } catch (_) { /* noop */ }
    }
  }
}

let client = null;

function activate(context) {
  const output = vscode.window.createOutputChannel('Othila 64');
  context.subscriptions.push(output);
  client = new HipatiaClient(context, output);
  client.register();
  client.start();
  context.subscriptions.push({ dispose: () => { if (client) client.dispose(); client = null; } });
}

function deactivate() {
  if (client) {
    client.dispose();
    client = null;
  }
}

module.exports = { activate, deactivate };
