import type { Request } from '../types.ts'
import { globals } from './developer.ts'
import type { Operation, PackageManager } from './model.ts'
import { packageKey } from './model.ts'
import { scoop } from './scoop.ts'
import { winget } from './winget.ts'

export function registry(adapters: PackageManager[]) {
  const owners = new Map<string, PackageManager>()
  for (const adapter of adapters) {
    if (!/^[a-z][a-z0-9-]*$/.test(adapter.id) || owners.has(adapter.id))
      throw Error(`Invalid or duplicate package manager ID: ${adapter.id}`)
    owners.set(adapter.id, adapter)
  }
  const owner = (request: Request) => {
    const adapter = owners.get(request.manager)
    if (!adapter || !Object.hasOwn(adapter.operations, request.kind))
      throw Error(`Unknown package operation: ${request.manager}/${request.kind}`)
    return adapter
  }
  const operation = (request: Request) => {
    const handle = owner(request).operations[request.kind] as (request: Request) => Operation
    return handle(request)
  }
  const key = (request: Request) => {
    const id = 'id' in request ? request.id : operation(request).targetId
    return id ? packageKey(owner(request), id, request.instance) : undefined
  }
  return { managers: adapters, owner, key, operation }
}

export const { managers, owner, operation, key: requestKey } = registry([scoop, winget, ...globals])

export function managerSummary(requests: Request[]) {
  const counts = new Map<PackageManager, number>()
  for (const req of requests) {
    const manager = owner(req)
    counts.set(manager, (counts.get(manager) ?? 0) + 1)
  }
  return [...counts].map(([m, count]) => `${m.name} × ${count}`).join('  ·  ')
}
