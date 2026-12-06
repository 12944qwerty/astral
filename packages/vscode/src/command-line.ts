import { existsSync } from 'node:fs'
import { join } from 'node:path'

export const DEVICE_COMMANDS = new Set(['push', 'save', 'eval', 'errors'])

const REPOSITORY_RUNNER = ['cargo', 'run', '-q', '-p', 'astral-tools', '--bin', 'astral-dev', '--']

export function insideAstralRepository(root: string): boolean {
	return existsSync(join(root, 'packages', 'core', 'Cargo.toml')) && existsSync(join(root, 'packages', 'tools', 'cli', 'editor.rs'))
}

export function commandLine(configured: string, root: string | undefined): string[] {
	const trimmed = configured.trim()
	if (trimmed) return trimmed.split(/\s+/)
	if (root && insideAstralRepository(root)) return REPOSITORY_RUNNER
	return ['astral-dev']
}

export function mergedList(current: unknown, wanted: unknown[]): unknown[] {
	const merged = Array.isArray(current) ? [...current] : []
	for (const item of wanted) if (!merged.includes(item)) merged.push(item)
	return merged
}

export type DeviceError = { file: string; line: number; message: string }

export function deviceErrors(stdout: string): DeviceError[] {
	const parsed: unknown = JSON.parse(stdout.trim().split('\n').at(-1) || '[]')
	return Array.isArray(parsed) ? parsed.filter(isDeviceError) : []
}

function isDeviceError(value: unknown): value is DeviceError {
	if (typeof value !== 'object' || value === null) return false
	const candidate = value as Record<string, unknown>
	return typeof candidate.file === 'string' && typeof candidate.line === 'number' && typeof candidate.message === 'string'
}
