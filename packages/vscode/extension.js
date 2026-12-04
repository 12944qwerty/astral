const vscode = require('vscode')
const fs = require('fs')
const path = require('path')
const { spawn } = require('child_process')
const { DEVICE_COMMANDS, pluginFolder, commandLine, sdkDirectory, languageServerSettings, mergedList, shouldPush } = require('./helpers')

const PUSH_DELAY_MS = 300

let output
let status
const pendingPushes = new Map()

function settings() {
	return vscode.workspace.getConfiguration('astral')
}

function workspaceRoot(uri) {
	const folder = uri ? vscode.workspace.getWorkspaceFolder(uri) : vscode.workspace.workspaceFolders?.[0]
	return folder?.uri.fsPath
}

function run(subcommand, folder, root) {
	const [program, ...prefix] = commandLine(settings().get('cli'), root)
	const environment = { ...process.env }
	const device = settings().get('device')
	if (device && DEVICE_COMMANDS.has(subcommand)) environment.DEVICE = device
	const argumentsList = [...prefix, subcommand, ...(folder ? [folder] : [])]
	output.appendLine(`$ ${program} ${argumentsList.join(' ')}`)
	return new Promise(resolve => {
		const child = spawn(program, argumentsList, { cwd: root || folder, env: environment })
		child.stdout.on('data', data => output.append(data.toString()))
		child.stderr.on('data', data => output.append(data.toString()))
		child.on('error', error => {
			output.appendLine(`Failed to run ${program}: ${error.message}`)
			resolve(1)
		})
		child.on('close', code => resolve(code ?? 1))
	})
}

function showResult(label, code) {
	status.text = code === 0 ? `$(check) astral: ${label}` : `$(error) astral: ${label} failed`
	status.show()
	if (code !== 0) output.show(true)
}

function activeFolder() {
	const editor = vscode.window.activeTextEditor
	if (!editor) return undefined
	const root = workspaceRoot(editor.document.uri)
	return root ? { folder: pluginFolder(editor.document.uri.fsPath, root), root } : undefined
}

function folderCommand(subcommand, label) {
	return async () => {
		const target = activeFolder()
		if (!target?.folder) {
			vscode.window.showWarningMessage('Open a file inside an astral plugin folder first.')
			return
		}
		showResult(label, await run(subcommand, target.folder, target.root))
	}
}

function schedulePush(document) {
	if (!settings().get('pushOnSave') || !shouldPush(document.uri.fsPath)) return
	const root = workspaceRoot(document.uri)
	const folder = root && pluginFolder(document.uri.fsPath, root)
	if (!folder) return
	clearTimeout(pendingPushes.get(folder))
	pendingPushes.set(
		folder,
		setTimeout(async () => {
			pendingPushes.delete(folder)
			showResult(`pushed ${path.basename(folder)}`, await run('push', folder, root))
		}, PUSH_DELAY_MS),
	)
}

async function setUpLanguageServer(announce) {
	const root = workspaceRoot()
	const sdk = sdkDirectory()
	if (!fs.existsSync(path.join(sdk, 'pluto.lua'))) {
		const code = await run('sdk', undefined, root)
		if (code !== 0) {
			if (announce) vscode.window.showErrorMessage('Could not install the astral SDK; see the astral output.')
			return
		}
	}
	const lua = vscode.workspace.getConfiguration('Lua')
	for (const [key, value] of Object.entries(languageServerSettings(sdk))) {
		const next = Array.isArray(value) ? mergedList(lua.get(key), value) : value
		await lua.update(key, next, vscode.ConfigurationTarget.Workspace)
	}
	if (announce) vscode.window.showInformationMessage('astral completion is set up for this workspace.')
}

function activate(context) {
	output = vscode.window.createOutputChannel('astral')
	status = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Left)
	status.command = 'workbench.action.output.toggleOutput'
	context.subscriptions.push(
		output,
		status,
		vscode.commands.registerCommand('astral.push', folderCommand('push', 'pushed')),
		vscode.commands.registerCommand('astral.test', folderCommand('test', 'tests passed')),
		vscode.commands.registerCommand('astral.lint', folderCommand('lint', 'lint clean')),
		vscode.commands.registerCommand('astral.setupLanguageServer', () => setUpLanguageServer(true)),
		vscode.workspace.onDidSaveTextDocument(schedulePush),
	)
	if (!vscode.workspace.getConfiguration('Lua').get('runtime.plugin')) setUpLanguageServer(false)
}

function deactivate() {
	for (const timer of pendingPushes.values()) clearTimeout(timer)
}

module.exports = { activate, deactivate }
