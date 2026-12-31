import { RefreshCw } from 'lucide-react'
import { useState } from 'react'
import { usePilot } from '../lib/context.ts'
import type { Connection } from '../lib/managers/useLibrary.ts'
import type { PackageSource } from '../lib/types.ts'
import { Button, Select, Tool } from './Base.tsx'

// A source alias is useful only within the manager that discovered it. Keep
// the candidate separate so inspecting or testing it never changes the source.
export function SourcePicker({
  connection,
  fallback,
}: {
  connection: Connection
  fallback: PackageSource
}) {
  const { t, client, configure, prefs, library } = usePilot()
  const { manager, selection, busy, sourceOptions } = connection
  const error = sourceOptions?.error
  const options = sourceOptions?.data ?? []
  const loading = !sourceOptions || sourceOptions.pending
  const [selected, choose] = useState(selection?.name ?? fallback.name)
  const [saving, setSaving] = useState(false)
  const [testing, setTesting] = useState(false)
  const [probe, setProbe] = useState<{ elapsed?: number | null; error?: string }>()
  const defaultSource = options.find((s) => s.name.toLowerCase() === fallback.name) ?? fallback
  const active = selection ?? defaultSource
  const draft = options.find((s) => s.name.toLowerCase() === selected.toLowerCase())
  const unavailable =
    !loading && !error && !options.some((s) => s.name === active.name && s.url === active.url)
  const changed = !!draft && (draft.name !== active.name || draft.url !== active.url)
  const label = t(`${manager.name} 索引源`, `${manager.name} index source`)
  const save = async (choice?: PackageSource) => {
    const managerSources = { ...prefs.managerSources }
    if (choice && choice.name !== defaultSource.name) managerSources[manager.id] = choice
    else delete managerSources[manager.id]
    setSaving(true)
    try {
      if (await configure({ managerSources })) {
        choose(choice?.name ?? defaultSource.name)
        setProbe(undefined)
      }
    } finally {
      setSaving(false)
    }
  }
  const check = async () => {
    if (!draft) return
    setTesting(true)
    setProbe(undefined)
    try {
      setProbe({ elapsed: await client.testSource(manager.id, draft) })
    } catch (e) {
      setProbe({ error: String(e) })
    } finally {
      setTesting(false)
    }
  }
  const disabled = saving || testing || loading
  const entries: [string, string][] = options.map(({ name }) => [
    name,
    name === defaultSource.name ? `${name} · ${t('默认', 'Default')}` : name,
  ])
  if (!draft) entries.unshift([selected, selected])
  return (
    <div className="setting-row source-picker" data-manager={manager.id}>
      <div>
        <h3>{label}</h3>
        <small>
          {t('当前', 'Active')} · <b>{active.name}</b> · {active.url}
        </small>
        <small>
          {t(
            '仅影响 Pilot，切换后将重新读取清单。系统软件源保持不变。',
            'Applies in Pilot only. Changing the source reloads this inventory and leaves system sources unchanged.',
          )}
        </small>
      </div>
      <div className="button-row">
        <Select
          value={draft?.name ?? selected}
          label={label}
          options={entries}
          disabled={disabled}
          onChange={(name) => {
            choose(name)
            setProbe(undefined)
          }}
        />
        <Tool
          label={t('重新读取软件源', 'Refresh source list')}
          icon={RefreshCw}
          disabled={disabled}
          onClick={() => {
            setProbe(undefined)
            library.refreshSources(manager.id)
          }}
        />
        <Button kind="quiet" busy={testing} disabled={!draft || disabled} onClick={() => void check()}>
          {t('测试索引', 'Test index')}
        </Button>
        {changed && (
          <Button kind="primary" disabled={disabled || busy} onClick={() => void save(draft)}>
            {t('使用此源', 'Use source')}
          </Button>
        )}
        {selection && (
          <Button disabled={busy || saving || testing} onClick={() => void save()}>
            {t('恢复默认源', 'Restore default')}
          </Button>
        )}
      </div>
      {changed && (
        <small>
          {t('待选', 'Selected')} · {draft.url}
        </small>
      )}
      <small
        aria-live="polite"
        className={error || probe?.error || unavailable ? 'error' : probe ? 'success' : ''}
      >
        {loading
          ? t('读取软件源…', 'Reading sources…')
          : error ||
            probe?.error ||
            (probe
              ? probe.elapsed === null
                ? t('预览模式不会联网', 'Preview does not access the network')
                : t(`索引可访问 · ${probe.elapsed} ms`, `Index reachable · ${probe.elapsed} ms`)
              : unavailable
                ? t(
                    '当前源未在本机源列表中找到，请重新选择。',
                    'The current source is unavailable. Choose a configured source.',
                  )
                : '')}
      </small>
    </div>
  )
}
