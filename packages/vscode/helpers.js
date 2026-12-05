const fs = require('fs')
const os = require('os')
const path = require('path')

const DEVICE_COMMANDS = new Set(['push', 'status', 'logs', 'eval'])

function pluginFolder(file, stop) {
	let directory = path.dirname(file)
	while (directory.startsWith(stop)) {
		if (fs.existsSync(path.join(directory, 'manifest.toml'))) return directory
		const parent = path.dirname(directory)
		if (parent === directory) break
		directory = parent
	}
	return undefined
}

function insideAstralRepository(root) {
	return fs.existsSync(path.join(root, 'packages', 'core', 'Cargo.toml')) && fs.existsSync(path.join(root, 'packages', 'tools', 'cli', 'author.rs'))
}

function commandLine(configured, root) {
	if (configured.trim()) return configured.trim().split(/\s+/)
	if (root && insideAstralRepository(root)) return ['cargo', 'run', '-q', '-p', 'astral-tools', '--bin', 'astral-dev', '--']
	return ['astral-dev']
}

function sdkDirectory(environment = process.env) {
	const data = environment.XDG_DATA_HOME
	return data ? path.join(data, 'astral', 'sdk') : path.join(environment.HOME || os.homedir(), '.local', 'share', 'astral', 'sdk')
}

function languageServerSettings(sdk) {
	return {
		'runtime.version': 'Lua 5.4',
		'runtime.plugin': path.join(sdk, 'pluto.lua'),
		'runtime.nonstandardSymbol': ['!=', '+=', '-=', '*=', '/=', '%=', '//=', '^=', '|=', '&=', '<<=', '>>=', 'continue'],
		'workspace.library': [path.join(sdk, 'library')],
		'diagnostics.globals': ['astral', 'arg'],
	}
}

function mergedList(current, wanted) {
	const merged = Array.isArray(current) ? [...current] : []
	for (const item of wanted) if (!merged.includes(item)) merged.push(item)
	return merged
}

function shouldPush(file) {
	return /\.(lua|toml|png|json)$/.test(file) && !file.split(path.sep).includes('tests')
}

module.exports = { DEVICE_COMMANDS, pluginFolder, insideAstralRepository, commandLine, sdkDirectory, languageServerSettings, mergedList, shouldPush }
