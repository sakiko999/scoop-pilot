import type { CSSProperties } from 'react'
import { useId, useMemo, useState } from 'react'
import { active, bytes, daySeries, shortDate } from '../lib/catalog.ts'
import { usePilot } from '../lib/context.ts'

function Curve({
  values,
  format,
  live,
}: {
  values: number[]
  format: (n: number) => string
  live: boolean
}) {
  const { catalog, t } = usePilot()
  const id = useId().replaceAll(':', '')
  const [hover, setHover] = useState<number | null>(null)
  const series = live
    ? values
    : values.map((n, i) => (n * 2 + (values[i - 1] ?? n) + (values[i + 1] ?? n)) / 4)
  const max = Math.max(1, ...series)
  const points = series.map((n, i) => ({ x: (300 * i) / (series.length - 1), y: 74 - (n / max) * 55 }))
  const path = points.reduce((s, p, i) => {
    if (!i) return `M0 ${p.y}`
    const last = points[i - 1]
    const mid = (last.x + p.x) / 2
    return `${s} C${mid} ${last.y} ${mid} ${p.y} ${p.x} ${p.y}`
  }, '')
  const spot = hover == null ? null : points[hover]
  const label =
    hover === null
      ? null
      : live
        ? t(`${values.length - 1 - hover} 秒前`, `${values.length - 1 - hover} s ago`)
        : shortDate(catalog.scannedAt - (values.length - 1 - hover) * 86400000).slice(5)
  return (
    <>
      {spot && hover !== null && (
        <span className="metric-readout">
          {label} · {format(values[hover])}
        </span>
      )}
      <svg
        className="curve"
        aria-hidden="true"
        viewBox="0 0 300 84"
        preserveAspectRatio="none"
        onPointerMove={(e) => {
          const r = e.currentTarget.getBoundingClientRect()
          const fraction = Math.max(0, Math.min(1, (e.clientX - r.left) / r.width))
          setHover(Math.round(fraction * (values.length - 1)))
        }}
        onPointerLeave={() => setHover(null)}
      >
        <defs>
          <linearGradient id={`fade${id}`}>
            <stop offset="0%" stopColor="currentColor" stopOpacity="0" />
            <stop offset="28%" stopColor="currentColor" stopOpacity=".32" />
            <stop offset="70%" stopColor="currentColor" stopOpacity="1" />
          </linearGradient>
          <linearGradient id={`fill${id}`} x1="0" x2="0" y1="0" y2="1">
            <stop stopColor="currentColor" stopOpacity=".16" />
            <stop offset="100%" stopColor="currentColor" stopOpacity=".01" />
          </linearGradient>
        </defs>
        <path d={`${path} L300 84 H0 Z`} fill={`url(#fill${id})`} />
        <path
          d={path}
          fill="none"
          stroke={`url(#fade${id})`}
          vectorEffect="non-scaling-stroke"
          strokeWidth="1.65"
          strokeLinejoin="round"
        />
        {spot && (
          <>
            <path
              d={`M${spot.x} 0 V84`}
              stroke="currentColor"
              opacity=".4"
              strokeDasharray="3 3"
              vectorEffect="non-scaling-stroke"
            />
            <circle cx={spot.x} cy={spot.y} r="3" fill="currentColor" />
          </>
        )}
      </svg>
    </>
  )
}

export function Metrics() {
  const { catalog, jobs, t, go, speeds, library } = usePilot()
  const { installed, updates: updatable } = library
  const held = installed.filter((p) => p.installed?.held).length
  const activeTasks = jobs.filter(active)
  const speed = activeTasks.reduce((sum, task) => sum + (task.progress?.speed || 0), 0)
  const cacheAvailable = library.provider('cache')
  const [cacheSize, unit] = bytes(
    catalog.cache.reduce((sum, f) => sum + f.size, 0),
    2,
  ).split(' ')
  const [rate, speedUnit] = bytes(speed || 0).split(' ')
  const [installedHistory, updateHistory, bucketHistory, cacheHistory] = useMemo(() => {
    const series = (values: number[]) =>
      daySeries(
        values.map((stamp) => ({ stamp, value: 1 })),
        catalog.scannedAt,
      )
    return [
      series(installed.map((p) => p.installed?.updated ?? 0)),
      series(updatable.map((p) => p.modified ?? 0)),
      series(library.items.flatMap((p) => (p.latest && p.modified ? [p.modified] : []))),
      daySeries(
        (cacheAvailable ? catalog.cache : []).map((f) => ({ stamp: f.modified, value: f.size })),
        catalog.scannedAt,
      ),
    ]
  }, [catalog, installed, updatable, library.items, cacheAvailable])
  const metrics = [
    {
      label: t('已安装', 'Installed'),
      value: installed.length,
      unit: '',
      meta: t(`已锁定 ${held} 项`, `${held} held`),
      color: 'cyan',
      values: installedHistory,
      click: () => go('packages'),
      hint: t('近 30 天安装记录的变更数', 'Install records modified per day, last 30 days'),
    },
    {
      label: t('可更新', 'Updates'),
      value: updatable.length,
      unit: '',
      meta: library.loading
        ? t('正在检查…', 'Checking…')
        : library.connected.some(
              (c) => c.error || c.inventory?.ignored || c.inventory?.warning || !c.ready,
            )
          ? t('列表不完整', 'Partial results')
          : updatable.length
            ? t('查看可用更新', 'Review updates')
            : t('暂无可用更新', 'Up to date'),
      color: 'purple',
      values: updateHistory,
      click: () => go('updates'),
      hint: t('可更新清单的修改日期分布，近 30 天', 'Outdated manifests by last edit, last 30 days'),
    },
    {
      label: t('软件源', 'Sources'),
      value: library.sources.length,
      unit: '',
      meta: t(`${library.connected.length} 个包管理器`, `${library.connected.length} managers`),
      color: 'amber',
      values: bucketHistory,
      click: () => go('buckets'),
      hint: t('近 30 天本地清单的变更数', 'Local manifest edits per day, last 30 days'),
    },
    {
      label: t('下载缓存', 'Download cache'),
      value: cacheAvailable ? cacheSize : '—',
      unit: cacheAvailable ? unit : '',
      meta: cacheAvailable
        ? t(
            `${cacheAvailable.manager.name} · ${catalog.cache.length} 个文件`,
            `${cacheAvailable.manager.name} · ${catalog.cache.length} files`,
          )
        : t('未连接缓存源', 'No cache source'),
      color: 'green',
      values: cacheHistory,
      click: () => go('cache'),
      hint: t('近 30 天按修改日期统计的缓存大小', 'Cached bytes by date modified, last 30 days'),
    },
    {
      label: t('下载速度', 'Download'),
      value: rate,
      unit: `${speed ? speedUnit : 'KB'}/s`,
      meta: activeTasks.length
        ? t(`${activeTasks.length} 项任务`, `${activeTasks.length} tasks`)
        : t('当前空闲', 'Idle'),
      color: 'pink',
      values: speeds,
      click: () => go('tasks'),
      hint: t('最近 60 秒 MDM 报告的下载速度', 'MDM transfer speed over the last 60 seconds'),
    },
  ]
  return (
    <section className="metrics surface" aria-label={t('概览', 'Overview')}>
      {metrics.map((m) => (
        <button
          type="button"
          className="metric"
          style={{ '--series': `var(--${m.color})` } as CSSProperties}
          key={m.color}
          onClick={m.click}
          title={m.hint}
        >
          <span className="metric-label">
            <i />
            {m.label}
          </span>
          <Curve
            values={m.values}
            live={m.color === 'pink'}
            format={(n) =>
              m.color === 'pink' ? `${bytes(n)}/s` : m.color === 'green' ? bytes(n) : n.toLocaleString()
            }
          />
          <span className="metric-value">
            {m.value}
            {m.unit && <small>{m.unit}</small>}
          </span>
          <span className="metric-meta">{m.meta}</span>
        </button>
      ))}
    </section>
  )
}
