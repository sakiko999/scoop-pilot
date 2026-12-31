import { invoke, isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import type { Client, Mode, Notice } from './types.ts'

export const native = isTauri()
export const desktop = native ? getCurrentWindow() : null
export async function createClient(): Promise<Client> {
  const mode: Mode = native ? await invoke('mode') : { demo: true, mica: false, version: '0.2.0' }
  if (mode.demo) {
    const { previewClient } = await import('../preview/client.ts')
    return previewClient(mode)
  }
  return {
    mode,
    settings: () => invoke('settings'),
    configure: (settings) => invoke('configure', { settings }),
    catalog: () => invoke('catalog'),
    testGhproxy: (prefix) => invoke('test_ghproxy', { prefix }),
    sources: (manager) => invoke('manager_sources', { manager }),
    testSource: (manager, source) => invoke('test_manager_source', { manager, source }),
    inventory: (manager, checkUpdates) => invoke('manager_inventory', { manager, checkUpdates }),
    search: (manager, query, instance) => invoke('manager_search', { manager, query, instance }),
    details: (manager, id, instance) => invoke('manager_details', { manager, id, instance }),
    tasks: () => invoke('tasks'),
    downloadSamples: (taskId, downloadId) => invoke('download_samples', { taskId, downloadId }),
    refresh: () => invoke('refresh'),
    enqueue: (requests) => invoke('enqueue', { requests }),
    cancel: (id) => invoke('cancel', { id }),
    clearHistory: () => invoke('clear_history'),
    open: (target) => invoke('open_target', { target }),
    choosePath: (cli) => invoke('choose_path', { cli }),
    exportList: () => invoke('export_list'),
    subscribe: async (notify) => {
      const changed = await listen<Notice>('pilot:changed', (event) => notify(event.payload))
      const busy = await listen('pilot:busy', () => notify('busy'))
      return () => {
        changed()
        busy()
      }
    },
  }
}
