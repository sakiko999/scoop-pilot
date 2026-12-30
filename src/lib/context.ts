import { createContext, useContext } from 'react'
import type { Catalog, Client, Page, Request, Settings, Target, Task, Translate } from './types.ts'

export type Pilot = {
  t: Translate
  page: Page
  query: string
  setQuery: (query: string) => void
  catalog: Catalog
  jobs: Task[]
  speeds: number[]
  client: Client
  prefs: Settings
  refreshing: boolean
  go: (
    page: Page,
    options?: {
      query?: string
      bucket?: string
      packageId?: string
      taskId?: number
      section?: 'github-acceleration'
    },
  ) => void
  configure: (change: Partial<Settings>) => Promise<boolean>
  submit: (requests: Request[]) => void
  refresh: () => void
  copy: (text: string) => void
  open: (target: Target) => void
  toast: (message: string, error?: boolean) => void
  fail: (error: unknown) => void
  cancel: (task: Task) => void
  manifest: (id: string) => void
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
