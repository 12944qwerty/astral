import { spawn } from 'node:child_process'
import * as vscode from 'vscode'
import { DEVICE_COMMANDS, commandLine, mergedList } from './command-line'

const PUSH_DELAY_MS = 300

type Outcome = { code: number; stdout: string }

let output: vscode.OutputChannel
let status: vscode.StatusBarItem
const pendingSaves = new Map<string, ReturnType<typeof setTimeout>>()

function settings() {
	return vscode.workspace.getConfiguration('astral')
}

function workspaceRoot(uri?: vscode.Uri) {
	const folder = uri ? vscode.workspace.getWorkspaceFolder(uri) : vscode.workspace.workspaceFolders?.[0]
	return folder?.uri.fsPath
}

function environmentFor(action: string) {
	const device = settings().get<string>('device', '')
	return device && DEVICE_COMMANDS.has(action) ? { ...process.env, DEVICE: device } : process.env
}

function runEditor(action: string, file: string | undefined, root: string | undefined): Promise<Outcome> {
	const [program, ...prefix] = commandLine(settings().get<string>('cli', ''), root)
	const argumentList = [...prefix, 'editor', action, ...(file ? [file] : [])]
	output.appendLine(`$ ${program} ${argumentList.join(' ')}`)
	return new Promise(resolve => {
		let stdout = ''
		const child = spawn(program, argumentList, { cwd: root, env: environmentFor(action) })
		child.stdout.on('data', data => {
			stdout += data
			output.append(data.toString())
		})
		child.stderr.on('data', data => output.append(data.toString()))
		child.on('error', error => {
			output.appendLine(`Failed to run ${program}: ${error.message}`)
			resolve({ code: 1, stdout })
		})
		child.on('close', code => resolve({ code: code ?? 1, stdout }))
	})
}

function showResult(label: string, code: number) {
	status.text = code === 0 ? `$(check) astral: ${label}` : `$(error) astral: ${label} failed`
	status.show()
	if (code !== 0) output.show(true)
}

function fileCommand(action: string, label: string) {
	return async () => {
		const document = vscode.window.activeTextEditor?.document
		if (!document) {
			vscode.window.showWarningMessage('Open a file inside an astral plugin folder first.')
			return
		}
		const { code } = await runEditor(action, document.uri.fsPath, workspaceRoot(document.uri))
		showResult(label, code)
	}
}

function scheduleSave(document: vscode.TextDocument) {
	if (!settings().get<boolean>('pushOnSave', true)) return
	const file = document.uri.fsPath
	clearTimeout(pendingSaves.get(file))
	pendingSaves.set(
		file,
		setTimeout(async () => {
			pendingSaves.delete(file)
			const { code, stdout } = await runEditor('save', file, workspaceRoot(document.uri))
			if (code !== 0 || stdout.trim()) showResult('pushed', code)
		}, PUSH_DELAY_MS),
	)
}

async function applyLanguageServerSettings(wanted: Record<string, unknown>) {
	const lua = vscode.workspace.getConfiguration('Lua')
	for (const [key, value] of Object.entries(wanted)) {
		const next = Array.isArray(value) ? mergedList(lua.get(key), value) : value
		await lua.update(key, next, vscode.ConfigurationTarget.Workspace)
	}
}

async function setUpLanguageServer(announce: boolean) {
	const { code, stdout } = await runEditor('settings', undefined, workspaceRoot())
	if (code !== 0) {
		if (announce) vscode.window.showErrorMessage('Could not install the astral SDK; see the astral output.')
		return
	}
	await applyLanguageServerSettings(JSON.parse(stdout.trim().split('\n').at(-1) ?? '{}'))
	if (announce) vscode.window.showInformationMessage('astral completion is set up for this workspace.')
}

export function activate(context: vscode.ExtensionContext) {
	output = vscode.window.createOutputChannel('astral')
	status = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Left)
	status.command = 'workbench.action.output.toggleOutput'
	context.subscriptions.push(
		output,
		status,
		vscode.commands.registerCommand('astral.push', fileCommand('push', 'pushed')),
		vscode.commands.registerCommand('astral.test', fileCommand('test', 'tests passed')),
		vscode.commands.registerCommand('astral.lint', fileCommand('lint', 'lint clean')),
		vscode.commands.registerCommand('astral.setupLanguageServer', () => setUpLanguageServer(true)),
		vscode.workspace.onDidSaveTextDocument(scheduleSave),
	)
	if (!vscode.workspace.getConfiguration('Lua').get('runtime.plugin')) setUpLanguageServer(false)
}

export function deactivate() {
	for (const timer of pendingSaves.values()) clearTimeout(timer)
}
