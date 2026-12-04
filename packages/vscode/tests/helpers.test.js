import { describe, expect, test } from 'bun:test'
import fs from 'fs'
import os from 'os'
import path from 'path'
import { commandLine, languageServerSettings, mergedList, pluginFolder, sdkDirectory, shouldPush } from '../helpers.js'

const repository = path.resolve(import.meta.dir, '..', '..', '..')

describe('helpers', () => {
	test('finds the plugin folder above a module', () => {
		const plugin = path.join(repository, 'packages', 'addons', 'plugins', 'declutter')
		expect(pluginFolder(path.join(plugin, 'lib', 'preferences.lua'), repository)).toBe(plugin)
		expect(pluginFolder(path.join(repository, 'README.md'), repository)).toBeUndefined()
	})

	test('uses cargo inside the astral repository and astral-dev elsewhere', () => {
		expect(commandLine('', repository).slice(0, 2)).toEqual(['cargo', 'run'])
		expect(commandLine('', fs.mkdtempSync(path.join(os.tmpdir(), 'astral-')))).toEqual(['astral-dev'])
		expect(commandLine(' my-cli --flag ', repository)).toEqual(['my-cli', '--flag'])
	})

	test('points LuaLS at the SDK astral-dev installs', () => {
		const sdk = sdkDirectory({ HOME: '/home/someone' })
		expect(sdk).toBe('/home/someone/.local/share/astral/sdk')
		expect(sdkDirectory({ XDG_DATA_HOME: '/data' })).toBe('/data/astral/sdk')
		expect(languageServerSettings(sdk)['runtime.plugin']).toBe(path.join(sdk, 'pluto.lua'))
		expect(mergedList(['a'], ['a', 'b'])).toEqual(['a', 'b'])
	})

	test('pushes on plugin file saves but not on test saves', () => {
		expect(shouldPush('/p/main.lua')).toBe(true)
		expect(shouldPush('/p/i18n/en-US.toml')).toBe(true)
		expect(shouldPush('/p/tests/main-test.lua')).toBe(false)
		expect(shouldPush('/p/notes.md')).toBe(false)
	})
})
