import { describe, expect, test } from 'bun:test'
import { join } from 'node:path'
import { commandLine, deviceErrors, insideAstralRepository, mergedList } from '../src/command-line'

const repository = join(import.meta.dir, '..', '..', '..')

describe('commandLine', () => {
	test('uses the configured command', () => {
		expect(commandLine('  astral-dev --verbose ', repository)).toEqual(['astral-dev', '--verbose'])
	})

	test('runs through cargo inside the astral repository', () => {
		expect(insideAstralRepository(repository)).toBe(true)
		expect(commandLine('', repository).slice(0, 2)).toEqual(['cargo', 'run'])
	})

	test('falls back to astral-dev on the PATH', () => {
		expect(commandLine('', '/')).toEqual(['astral-dev'])
		expect(commandLine('', undefined)).toEqual(['astral-dev'])
	})
})

describe('mergedList', () => {
	test('keeps existing entries and appends missing ones once', () => {
		expect(mergedList(['a', 'b'], ['b', 'c'])).toEqual(['a', 'b', 'c'])
		expect(mergedList(undefined, ['x'])).toEqual(['x'])
	})
})

describe('deviceErrors', () => {
	test('reads the last JSON line and drops malformed entries', () => {
		const stdout = 'mbx noise\n[{"file":"/p/main.lua","line":3,"message":"boom"},{"file":1}]\n'
		expect(deviceErrors(stdout)).toEqual([{ file: '/p/main.lua', line: 3, message: 'boom' }])
		expect(deviceErrors('')).toEqual([])
	})
})
