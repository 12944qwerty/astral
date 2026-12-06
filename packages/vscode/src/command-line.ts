import { existsSync } from 'node:fs'
import { join } from 'node:path'

export const DEVICE_COMMANDS = new Set(['push', 'save'])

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
