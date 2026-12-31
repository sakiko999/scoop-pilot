import { useEffect, useMemo, useRef, useState } from 'react'
import { active } from '../catalog.ts'
import type { Catalog, Client, PackageSource, Settings, Task } from '../types.ts'
import { managers, owner, requestKey } from './index.ts'
import type { Feature, Inventory, ManagedPackage, Matches, PackageManager, Source } from './model.ts'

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
  selection?: PackageSource
  sourceOptions?: Result<PackageSource[]>
  finished: number
}

export function useLibrary(
  client: Client,
  catalog: Catalog,
  prefs: Settings,
  jobs: Task[],
  refreshId: number,
) {
  const consumedChecks = useRef(new Map<string, number>())
  const [checks, setChecks] = useState<Record<string, { base: string; serial: number }>>({})
  const local = useMemo(
    () =>
      managers.map((manager) => {
        const enabled = !prefs.disabledManagers.includes(manager.id)
        const path = manager.detect
          ? manager.detect(catalog.environment)
          : (catalog.environment.tools[manager.id] ?? null)
        const connected = enabled && !!path
        const ready = connected && (manager.ready?.(catalog.environment) ?? true)
        return {
          manager,
          enabled,
          selection: prefs.managerSources?.[manager.id],
          path,
          ready,
          inventory: connected ? manager.local?.(catalog) : undefined,
        }
      }),
    [catalog, prefs.disabledManagers, prefs.managerSources],
  )

  const { plans, states } = useMemo(() => {
    const plans: Plan<Inventory>[] = []
    const states = local.map((state) => {
      const { manager, path, ready } = state
      const tasks = jobs.filter((job) => owner(job.request) === manager)
      const busy = tasks.some(active)
      const finished = tasks.find((job) => !active(job))?.id ?? 0
      const base = JSON.stringify([path, refreshId, finished, state.selection])
      const check = checks[manager.id]
      const checkUpdates = ready && check?.base === base
      const stamp = JSON.stringify([base, checkUpdates ? check.serial : 0])
      if (manager.load && ready) {
        const read = manager.load
        plans.push({
          id: manager.id,
          stamp,
          paused: busy,
          read: () => {
            const requested = checkUpdates && consumedChecks.current.get(manager.id) !== check.serial
            if (requested) consumedChecks.current.set(manager.id, check.serial)
            return read(client, requested, state.selection)
          },
        })
      }
      return { ...state, busy, stamp, finished, base }
    })
    return { plans, states }
  }, [local, client, jobs, refreshId, checks])

  // Resolve local source aliases independently of the online inventory.
  // A broken index must not prevent selecting a different one in Settings.
  const [sourceReads, updateSourceReads] = useState<Record<string, number>>({})
  const sourcePlans = useMemo(
    () =>
      local.flatMap(({ manager, path, ready }) => {
        if (!ready || !manager.defaultSource) return []
        return [
          {
            id: manager.id,
            stamp: JSON.stringify([path, refreshId, sourceReads[manager.id]]),
            read: () => client.sources(manager.id),
          },
        ]
      }),
    [local, refreshId, sourceReads, client],
  )
  const options = useReads<PackageSource[]>(sourcePlans, false)
  const snapshots = useReads(plans, true)
  return useMemo(() => {
    const connections: Connection[] = states.map((state) => {
      const snapshot = state.ready && state.manager.load ? snapshots[state.manager.id] : undefined
      const inventory = state.inventory ?? snapshot?.data
      const sourceOptions = options[state.manager.id]
      const source =
        state.selection ??
        sourceOptions?.data?.find(
          (s) => s.name.toLowerCase() === state.manager.defaultSource?.name.toLowerCase(),
        )
      return {
        ...state,
        inventory,
        sourceOptions,
        sources: state.enabled && state.path ? state.manager.sources(catalog, inventory, source) : [],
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
    const sync = connected.flatMap(({ manager, ready, selection }) =>
      ready &&
      manager.sync &&
      !running.some(
        (job) => job.request.manager === manager.id && job.request.kind === manager.sync?.kind,
      )
        ? [selection ? { ...manager.sync, source: selection } : manager.sync]
        : [],
    )
    const provider = (feature: Feature) => connected.find((c) => c.manager.features?.includes(feature))
    const checkUpdates = (scope: Connection[]) =>
      setChecks((previous) => {
        const next = { ...previous }
        for (const { manager, base, busy, ready } of states) {
          if (
            ready &&
            !busy &&
            manager.features?.includes('checkUpdates') &&
            scope.some((c) => c.manager === manager)
          ) {
            next[manager.id] = { base, serial: (previous[manager.id]?.serial ?? 0) + 1 }
          }
        }
        return next
      })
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
      provider,
      checkUpdates,
      refreshSources: (id: string) => updateSourceReads((old) => ({ ...old, [id]: (old[id] ?? 0) + 1 })),
      isReady,
      loading: connected.some((c) => c.pending),
      refreshId,
    }
  }, [states, snapshots, jobs, refreshId, catalog, options])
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
    return scope.flatMap(({ manager, finished, busy, path, inventory, selection }) => {
      const instance = inventory?.instance ?? undefined
      const read = manager.search
      if (!read || (manager.globalTools && !instance)) return []
      return [
        {
          id: manager.id,
          paused: busy,
          stamp: JSON.stringify([search, library.refreshId, finished, path, instance?.key, selection]),
          read: () => read(client, search.term, instance, selection),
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
