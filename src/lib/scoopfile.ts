import type { Catalog } from './types.ts'

export type Skipped =
  'unknown' | 'different' | 'installed' | 'repeated' | 'unavailable' | 'held' | 'global' | 'arch'
type Line = { name: string; version: string; source: string; info: string[] }
export type Scoopfile = { apps: Line[]; sources: Map<string, string> }
export type ImportItem = {
  line: number
  name: string
  version: string
  latest?: string
  id?: string
  reason?: Skipped
}

const field = (obj: unknown, key: string) => {
  if (!obj || typeof obj !== 'object') return ''
  const record = obj as Record<string, unknown>
  const value = record[key] ?? record[key.toLowerCase()]
  return typeof value === 'string' ? value.trim() : ''
}
const key = (value: string) => value.toLowerCase()
const valid = (value: string) =>
  /^[a-zA-Z0-9_][a-zA-Z0-9_+.-]{0,149}$/.test(value) && !value.endsWith('.')
function repository(value: string) {
  try {
    const url = new URL(value)
    if (url.protocol !== 'https:' || url.username || url.password || url.search || url.hash) return ''
    const path = url.pathname.replace(/\/$/, '').replace(/\.git$/i, '')
    return url.origin + (url.hostname === 'github.com' ? key(path) : path)
  } catch {
    return ''
  }
}

// Treat everything in an imported file as data. Only existing, locally
// indexed package IDs can become installation requests. Never apply config.
export function readScoopfile(raw: string): Scoopfile {
  const data = JSON.parse(raw.replace(/^\uFEFF/, ''))
  const apps = data?.apps ?? data?.Apps
  const buckets = data?.buckets ?? data?.Buckets ?? []
  if (!Array.isArray(apps) || !apps.length || apps.length > 2000 || !Array.isArray(buckets))
    throw Error('Invalid Scoopfile')
  const sources = new Map<string, string>()
  for (const bucket of buckets) {
    const name = key(field(bucket, 'Name'))
    if (valid(name)) sources.set(name, sources.has(name) ? '' : repository(field(bucket, 'Source')))
  }
  return {
    sources,
    apps: apps.map((app) => ({
      name: field(app, 'Name'),
      version: field(app, 'Version'),
      source: field(app, 'Source'),
      info: key(field(app, 'Info'))
        .split(',')
        .map((s) => s.trim()),
    })),
  }
}

export function planImport(file: Scoopfile, catalog: Catalog): ImportItem[] {
  const local = new Map(catalog.buckets.map((b) => [key(b.name), repository(b.source ?? '')]))
  const packages = new Map(catalog.packages.map((p) => [key(p.id), p]))
  const installed = new Set(catalog.packages.filter((p) => p.installed).map((p) => key(p.name)))
  const seen = new Set<string>()
  return file.apps.map(({ name, source, version, info }, line): ImportItem => {
    const app = key(name)
    const bucket = key(source)
    const base = { line, name: valid(name) ? name : '—', version: valid(version) ? version : '—' }
    const skip = (reason: Skipped): ImportItem => ({ ...base, reason })
    if (!valid(name) || !valid(source) || !local.has(bucket)) return skip('unknown')
    if (
      file.sources.has(bucket) &&
      (!file.sources.get(bucket) || local.get(bucket) !== file.sources.get(bucket))
    )
      return skip('different')
    if (installed.has(app)) return skip('installed')
    if (info.includes('global install')) return skip('global')
    if (info.includes('held package')) return skip('held')
    const item = packages.get(`${bucket}/${app}`)
    if (!item?.latest || !item.supported) return skip('unavailable')
    const arch = info.find((part) => ['32bit', '64bit', 'arm64'].includes(part))
    if (arch && arch !== item.arch) return skip('arch')
    if (seen.has(app)) return skip('repeated')
    seen.add(app)
    return { ...base, name: item.name, id: item.id, latest: item.latest }
  })
}
