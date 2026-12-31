import { createContext, useContext } from 'react'
import type { Filters } from './catalog.ts'
import type { ManagedPackage } from './managers/model.ts'

import type { Connection, Library } from './managers/useLibrary.ts'
import type {
  Catalog,
  Client,
  PackageView,
  Page,
  Request,
  Settings,
  Target,
  Task,
  Translate,
} from './types.ts'
export type Pilot = {
  library: Library
  searchOnline: () => void
  scope: Connection[]
  online: Connection[]
  filters: Filters
  setFilters: (value: Filters) => void
  t: Translate
  page: Page
  query: string
  setQuery: (query: string) => void
  catalog: Catalog
  jobs: Task[]
  view: PackageView
  setView: (view: PackageView) => void
  client: Client
  prefs: Settings
  refreshing: boolean
  go: (
    page: Page,
    options?: {
      view?: PackageView
      query?: string
      bucket?: string
      packageId?: string
      taskId?: number
      section?: 'github-acceleration' | 'package-managers'
    },
  ) => void
  configure: (change: Partial<Settings>) => Promise<boolean>
  submit: (requests: Request[], items?: ManagedPackage[]) => void
  refresh: () => void
  copy: (text: string) => void
  open: (target: Target) => void
  toast: (message: string, error?: boolean) => void
  fail: (error: unknown) => void
  cancel: (task: Task) => void
  details: (item: ManagedPackage) => void
  help: () => void
  importList: () => void
  exportList: () => void
}
export const PilotContext = createContext<Pilot | null>(null)
export function usePilot(): Pilot {
  const value = useContext(PilotContext)
  if (!value) throw Error('Scoop Pilot not initialized')
  return value
}
