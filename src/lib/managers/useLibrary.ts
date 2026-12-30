import { useEffect, useMemo, useRef, useState } from 'react'
import { active } from '../catalog.ts'
import type { Catalog, Client, Settings, Task } from '../types.ts'
import { managers, owner, requestKey } from './index.ts'
import type { Inventory, ManagedPackage, Matches, PackageManager, Source } from './model.ts'

type Plan<T> = { paused?: boolean; id: string; stamp: string; read: () => Promise<T> }
type Result<T> = { stamp: string; data?: T; error?: string; pending: boolean }

// A slow provider must not delay its peers. Replacing/removing a plan invalidates
// only its own ticket, including when a manager is disabled and re-enabled.
function useReads<T>(plans: Plan<T>[], keepPrevious: boolean) {
  const tickets = useRef(new Map<string, Plan<T>>())
  const [results, set] = useState<Record<string, Result<T>>>({})
  useEffect(() => {
    const reads = tickets.current
    return () => reads.clear()
  }, [])
  useEffect(() => {
    const reads = tickets.current
    for (const id of reads.keys()) {
      if (plans.some((plan) => plan.id === id)) continue
      reads.delete(id)
      set((old) => {
        const next = { ...old }
        delete next[id]
        return next
      })
    }
    for (const plan of plans) {
      const { id, stamp } = plan
      if (plan.paused || reads.get(id)?.stamp === stamp) continue
      reads.set(id, plan)
      const update = (value: Partial<Result<T>>) => {
        if (reads.get(id) !== plan) return
        set((old) => ({
          ...old,
          [id]: {
            stamp,
            pending: false,
            data: keepPrevious ? old[id]?.data : undefined,
            ...value,
          },
        }))
      }
      update({ pending: true })
      plan.read().then(
        (data) => update({ data }),
        (error) => update({ error: String(error) }),
      )
    }
  }, [plans, keepPrevious])
  return results
}

export type Connection = {
  manager: PackageManager
  enabled: boolean
  path: string | null
  ready: boolean
  busy: boolean
  pending: boolean
  inventory?: Inventory
  error?: string
  sources: Source[]
  synced: number
}

export function useLibrary(
  client: Client,
  catalog: Catalog,
  prefs: Settings,
  jobs: Task[],
  refreshId: number,
) {
  const local = useMemo(
    () =>
      managers.map((manager) => {
        const enabled = !prefs.disabledManagers.includes(manager.id)
        const path = manager.detect(catalog.environment)
        const connected = enabled && !!path
        const ready = connected && (manager.ready?.(catalog.environment) ?? true)
        return {
          manager,
          enabled,
          path,
          ready,
          sources: connected ? manager.sources(catalog) : [],
          inventory: connected ? manager.local?.(catalog) : undefined,
        }
      }),
    [catalog, prefs.disabledManagers],
  )

  const { plans, states } = useMemo(() => {
    const plans: Plan<Inventory>[] = []
    const states = local.map((state) => {
      const { manager, path, ready } = state
      const tasks = jobs.filter((job) => owner(job.request) === manager)
      const busy = tasks.some(active)
      const finished = tasks.find((job) => !active(job))?.id ?? 0
      const synced =
        tasks.find((job) => job.request.kind === manager.sync?.kind && job.phase === 'succeeded')?.id ??
        0
      const stamp = JSON.stringify([path, refreshId, finished])
      if (manager.load && ready) {
        const read = manager.load
        plans.push({ id: manager.id, stamp, paused: busy, read: () => read(client) })
      }
      return { ...state, busy, stamp, synced }
    })
    return { plans, states }
  }, [local, client, jobs, refreshId])

  const snapshots = useReads(plans, true)
  return useMemo(() => {
    const connections: Connection[] = states.map((state) => {
      const snapshot = state.ready && state.manager.load ? snapshots[state.manager.id] : undefined
      return {
        ...state,
        inventory: state.inventory ?? snapshot?.data,
        pending: !!(
          state.ready &&
          state.manager.load &&
          (!snapshot || snapshot.pending || snapshot.stamp !== state.stamp)
        ),
        error: snapshot?.error,
      }
    })
    const connected = connections.filter((c) => c.enabled && c.path)
    const sources = connected.flatMap((c) => c.sources)
    const items: ManagedPackage[] = connected.flatMap(({ inventory, pending, error }) => {
      const items = inventory?.packages ?? []
      if (!pending && !error) return items
      return items.map((item) => ({ ...item, actions: {} }))
    })
    const installed = items.filter((item) => item.installed)
    const updates = installed.filter((item) => item.actions.update)
    const running = jobs.filter(active)
    const pending = new Map<string, number>()
    for (const job of running) {
      const key = requestKey(job.request)
      if (key) pending.set(key, job.id)
    }
    const sync = connected.flatMap(({ manager, ready }) =>
      ready && manager.sync && !running.some((job) => job.request.kind === manager.sync?.kind)
        ? [manager.sync]
        : [],
    )
    const isEnabled = (id: string) => connections.some((c) => c.enabled && c.manager.id === id)
    const isReady = (id: string) => connected.some((c) => c.ready && c.manager.id === id)
    return {
      connections,
      connected,
      sources,
      items,
      installed,
      updates,
      sync,
      pending,
      isEnabled,
      isReady,
      loading: connected.some((c) => c.pending),
      refreshId,
    }
  }, [states, snapshots, jobs, refreshId])
}

export type Library = ReturnType<typeof useLibrary>
export type Search = { term: string; serial: number }

export function useSearch(
  client: Client,
  library: Library,
  search: Search | undefined,
  scope: Connection[],
) {
  const plans = useMemo(() => {
    if (!search?.term) return []
    return scope.flatMap(({ manager, synced, path }) => {
      const read = manager.search
      if (!read) return []
      return [
        {
          id: manager.id,
          stamp: JSON.stringify([search, library.refreshId, synced, path]),
          read: () => read(client, search.term),
        },
      ]
    })
  }, [search, client, scope, library.refreshId])
  const snapshots = useReads<Matches>(plans, false)
  return useMemo(() => {
    const results: Matches[] = []
    const errors: string[] = []
    let loading = false
    for (const { id, stamp } of plans) {
      const state = snapshots[id]
      const connection = scope.find((c) => c.manager.id === id)
      if (!state || state.stamp !== stamp || state.pending) loading = true
      else if (state.error) errors.push(`${connection?.manager.name} · ${state.error}`)
      else if (state.data) {
        // Even a successful online search must not override a failed or
        // incomplete installed inventory with a fresh install action.
        results.push(
          connection?.inventory && !connection.error && !connection.pending
            ? state.data
            : {
                ...state.data,
                packages: state.data.packages.map((item) => ({ ...item, actions: {} })),
              },
        )
      }
    }
    return { results, errors, loading }
  }, [snapshots, plans, scope])
}
