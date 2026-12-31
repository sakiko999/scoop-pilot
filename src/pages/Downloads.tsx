import {
  CheckCircle2,
  CircleAlert,
  Download,
  FileDown,
  ListTodo,
  LoaderCircle,
  Search,
  Square,
  SquareTerminal,
  XCircle,
} from 'lucide-react'
import { useEffect, useId, useState } from 'react'
import { Button, Empty } from '../components/Base.tsx'
import { Toolbar } from '../components/Chrome.tsx'
import { bytes, clock, targetName } from '../lib/catalog.ts'
import { usePilot } from '../lib/context.ts'
import { duration, eta, nearestPoint, plotSeries, rate, transferStatus } from '../lib/downloads.ts'
import { owner } from '../lib/managers/index.ts'
import type { SpeedPoint, Task, Transfer } from '../lib/types.ts'

const ticks = [0, 0.25, 0.5, 0.75, 1]

function SpeedChart({ samples, elapsed }: { samples: SpeedPoint[]; elapsed: number }) {
  const { t } = usePilot()
  const gradient = useId()
  const [cursor, setCursor] = useState<number>()
  const { start, end, top, locations, segments } = plotSeries(samples, elapsed)
  if (!locations.length)
    return (
      <p className="chart-empty">
        {t('最近 60 秒没有速度样本', 'No speed samples in the last 60 seconds')}
      </p>
    )
  const index = cursor === undefined ? locations.length - 1 : Math.min(cursor, locations.length - 1)
  const { point, x, y } = locations[index]
  const time = (ms: number) =>
    end - start < 10000 ? `${(ms / 1000).toFixed(end - start < 1000 ? 3 : 2)} s` : duration(ms)
  const label = `${time(point.elapsed)} · ${rate(point.speed)} · ${bytes(point.downloaded)}`
  return (
    <div className="speed-chart">
      <div className="speed-axis">
        {ticks.map((v) => (
          <span key={v} style={{ top: `${v * 100}%` }}>
            {rate((1 - v) * top)}
          </span>
        ))}
      </div>
      <div className="speed-plot">
        {ticks.map((v) => (
          <div key={v} className="speed-grid" style={{ top: `${v * 100}%` }} />
        ))}
        <svg viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">
          <defs>
            <linearGradient id={gradient} x1="0" x2="0" y1="0" y2="1">
              <stop offset="0" stopColor="currentColor" stopOpacity=".2" />
              <stop offset="1" stopColor="currentColor" stopOpacity=".015" />
            </linearGradient>
          </defs>
          {segments.map((line) => {
            if (line.length === 1) return null
            const path = line.map(({ x, y }, i) => `${i ? 'L' : 'M'}${x},${y}`).join(' ')
            return (
              <g key={line[0].point.elapsed}>
                <path d={`${path} V100 H${line[0].x} Z`} fill={`url(#${gradient})`} />
                <path
                  className="speed-line"
                  d={path}
                  stroke="currentColor"
                  strokeWidth="2"
                  strokeLinejoin="round"
                  strokeLinecap="round"
                  fill="none"
                  vectorEffect="non-scaling-stroke"
                />
              </g>
            )
          })}
        </svg>
        {segments.map(
          (line) =>
            line.length === 1 && (
              <i
                key={line[0].point.elapsed}
                className="sample-dot"
                style={{ left: `${line[0].x}%`, top: `${line[0].y}%` }}
              />
            ),
        )}
        <i className="sample-dot focus-point" style={{ left: `${x}%`, top: `${y}%` }} />
        {cursor !== undefined && (
          <>
            <div className="sample-guide" style={{ left: `${x}%` }} />
            <div
              className="sample-info"
              style={{
                left: `clamp(74px, ${x}%, 100% - 74px)`,
                top: y > 48 ? '5%' : 'auto',
                bottom: y > 48 ? 'auto' : '5%',
              }}
            >
              <span>
                {time(point.elapsed)} · {bytes(point.downloaded)}
              </span>
              <strong>{rate(point.speed)}</strong>
              {point.connections != null && (
                <span>
                  {point.connections} {t('个连接', 'connections')}
                </span>
              )}
            </div>
          </>
        )}
        <input
          className="sample-picker"
          aria-label={t('查看速度采样', 'Inspect speed sample')}
          aria-valuetext={label}
          type="range"
          min={0}
          max={locations.length - 1}
          value={index}
          onChange={(e) => setCursor(e.currentTarget.valueAsNumber)}
          onFocus={() => setCursor(index)}
          onBlur={() => setCursor(undefined)}
          onPointerMove={(e) => {
            const box = e.currentTarget.getBoundingClientRect()
            setCursor(nearestPoint(locations, (100 * (e.clientX - box.left)) / box.width))
          }}
          onPointerLeave={() => setCursor(undefined)}
        />
        <div className="time-axis">
          {ticks.map((v) => (
            <span key={v} style={{ left: `${v * 100}%` }}>
              {time(start + v * (end - start))}
            </span>
          ))}
        </div>
      </div>
    </div>
  )
}

function TransferBadge({ transfer }: { transfer: Transfer }) {
  const { t } = usePilot()
  const Icon = {
    downloading: Download,
    verifying: LoaderCircle,
    verified: CheckCircle2,
    failed: CircleAlert,
    cancelled: XCircle,
  }[transfer.state]
  return (
    <span className={`transfer-badge ${transfer.state}`}>
      <Icon size={15} className={transfer.state === 'verifying' ? 'spin' : undefined} />
      {transferStatus(transfer.state, t)}
    </span>
  )
}

type Entry = { key: string; task: Task; transfer: Transfer; name: string; manager: string }

function Details({ entry }: { entry: Entry }) {
  const { client, t } = usePilot()
  const { transfer, task, name, manager } = entry
  const { id, state, started, progress: p, peak } = transfer
  const [samples, setSamples] = useState<SpeedPoint[]>([])
  const [failed, setFailed] = useState(false)
  const [now, setNow] = useState(Date.now)
  const active = state === 'downloading'
  useEffect(() => {
    if (!active) return
    const timer = setInterval(() => setNow(Date.now()), 500)
    return () => clearInterval(timer)
  }, [active])
  // Only the open transfer requests samples. Re-read on each time bucket and
  // on completion, including files that finished before the panel was opened.
  const revision = peak === null ? null : `${state}-${Math.floor(transfer.elapsed / 250)}`
  useEffect(() => {
    if (revision === null) return
    let current = true
    void client
      .downloadSamples(task.id, id)
      .then((points) => {
        if (current) {
          setSamples(points)
          setFailed(false)
        }
      })
      .catch(() => {
        if (current) setFailed(true)
      })
    return () => {
      current = false
    }
  }, [client, task.id, id, revision])
  const elapsed = active ? Math.max(transfer.elapsed, now - started) : transfer.elapsed
  // Task summaries can advance between two reads of the sample buffer.
  const latest = samples.at(-1)
  const series =
    active && p?.speed != null && (!latest || latest.elapsed < transfer.elapsed)
      ? [
          ...samples,
          {
            elapsed: transfer.elapsed,
            speed: p.speed,
            downloaded: p.downloaded,
            connections: p.connections,
          },
        ]
      : samples
  const remaining = eta(transfer, elapsed)
  const fresh = active && elapsed - transfer.elapsed <= 3000
  const avg = p && elapsed > 0 ? (p.downloaded * 1000) / elapsed : null
  const percentage = p?.total ? Math.min(100, (100 * p.downloaded) / p.total) : null
  return (
    <section className="transfer-detail scroller">
      <div className="transfer-heading">
        <div>
          <h2 title={transfer.file}>{transfer.file}</h2>
          <p>
            {name} · {manager} · {transfer.transport}
            {transfer.viaProxy && ' · GHProxy'} · {clock(started)}
          </p>
        </div>
        <TransferBadge transfer={transfer} />
      </div>
      <div className="transfer-position">
        <div>
          <span>
            {p ? bytes(p.downloaded) : '—'}{' '}
            {p?.total ? ` / ${bytes(p.total)}` : active ? t(' · 大小未知', ' · Size unknown') : ''}
          </span>
          {percentage !== null && <strong>{percentage === 100 ? '100' : percentage.toFixed(1)}%</strong>}
        </div>
        {(active || !!p?.total) && (
          <progress
            aria-label={t('下载进度', 'Download progress')}
            max={p?.total || 1}
            value={p?.total ? p.downloaded : undefined}
          />
        )}
      </div>
      <section className="speed-section" aria-label={t('下载速度', 'Download speed')}>
        <div className="speed-heading">
          <h3>{t('下载速度', 'Download speed')}</h3>
          <small>
            {elapsed >= 60000 ? t('最近 60 秒', 'Last 60 seconds') : t('本次传输', 'This transfer')}
          </small>
          {active && <b>{fresh ? rate(p?.speed) : '—'}</b>}
        </div>
        {failed ? (
          <p className="chart-empty">{t('无法读取速度样本', 'Could not read speed samples')}</p>
        ) : series.length ? (
          <SpeedChart samples={series} elapsed={elapsed} />
        ) : (
          <p className="chart-empty">
            {active
              ? t('正在等待下载器上报速度…', 'Waiting for the downloader to report speed…')
              : t('这次传输没有速度样本', 'No speed samples for this transfer')}
          </p>
        )}
      </section>
      <dl className="transfer-stats">
        <div>
          <dt>{t('平均速度', 'Average')}</dt>
          <dd>{rate(avg)}</dd>
        </div>
        <div>
          <dt>{t('峰值速度', 'Peak')}</dt>
          <dd>{rate(peak)}</dd>
        </div>
        <div>
          <dt>{t('连接数', 'Connections')}</dt>
          <dd>{(active ? (fresh ? p?.connections : null) : latest?.connections) ?? '—'}</dd>
        </div>
        <div>
          <dt>{t('传输用时', 'Elapsed')}</dt>
          <dd>{elapsed < 10000 ? `${(elapsed / 1000).toFixed(2)} s` : duration(elapsed)}</dd>
        </div>
        {active && (
          <div>
            <dt>{t('预计剩余', 'Remaining')}</dt>
            <dd>{remaining === null ? '—' : duration(remaining)}</dd>
          </div>
        )}
      </dl>
    </section>
  )
}

export function Downloads({ initialTask }: { initialTask?: number }) {
  const { t, jobs, go, query, setQuery, cancel } = usePilot()
  const [selected, select] = useState<string>()
  const filter = query.trim().toLowerCase()
  const list = jobs
    .flatMap((task) =>
      (task.downloads ?? []).map((transfer) => ({
        name: targetName(task.request, t),
        manager: owner(task.request).name,
        key: `${task.id}/${transfer.id}`,
        task,
        transfer,
      })),
    )
    .filter(({ name, manager, transfer }) =>
      [name, manager, transfer.file, transfer.transport, transfer.viaProxy ? 'ghproxy' : '']
        .join(' ')
        .toLowerCase()
        .includes(filter),
    )
    .sort((a, b) => b.transfer.started - a.transfer.started)
  const entry =
    list.find((item) => item.key === selected) ??
    list.find((item) => item.task.id === initialTask) ??
    list[0]
  const busy = entry && ['downloading', 'verifying'].includes(entry.transfer.state)
  return (
    <>
      <Toolbar>
        {busy && (
          <Button icon={Square} onClick={() => cancel(entry.task)}>
            {t('取消任务', 'Cancel task')}
          </Button>
        )}
        <Button
          icon={entry ? SquareTerminal : ListTodo}
          onClick={() => go('tasks', { taskId: entry?.task.id })}
        >
          {entry ? t('查看任务日志', 'View task log') : t('查看任务', 'View tasks')}
        </Button>
      </Toolbar>
      {entry ? (
        <section className="workspace download-workspace">
          <div className="transfer-list">
            <h2>
              {t('本次会话', 'This session')}
              <span>{list.length}</span>
            </h2>
            <div className="scroller">
              {list.map(({ key, transfer, manager, name }) => (
                <button
                  type="button"
                  key={key}
                  className="transfer-item"
                  aria-pressed={entry.key === key}
                  onClick={() => select(key)}
                >
                  <div>
                    <b title={name}>{name}</b>
                    <TransferBadge transfer={transfer} />
                  </div>
                  <span title={transfer.file}>{transfer.file}</span>
                  <div>
                    <span>
                      {manager} · {transfer.transport}
                      {transfer.viaProxy && ' · GHProxy'}
                    </span>
                    <time>{clock(transfer.started)}</time>
                  </div>
                </button>
              ))}
            </div>
          </div>
          <Details key={entry.key} entry={entry} />
        </section>
      ) : (
        <section className="workspace download-empty">
          <Empty
            icon={filter ? Search : FileDown}
            title={
              filter
                ? t('没有匹配的下载', 'No matching downloads')
                : t('本次会话暂无下载记录', 'No downloads this session')
            }
            note={
              filter
                ? t('试试文件名、包名或下载器。', 'Try a file, package or downloader name.')
                : t(
                    '通过 MDM 或 curl 下载文件时，可在这里查看实时速度和进度。包管理器自行下载时，请查看任务日志。',
                    'Live speed and progress appear here for MDM and curl transfers. Check the task log for manager-native downloads.',
                  )
            }
            action={
              filter ? (
                <Button onClick={() => setQuery('')}>{t('清空搜索', 'Clear search')}</Button>
              ) : (
                <Button onClick={() => go('packages', { view: 'catalog' })}>
                  {t('浏览软件包', 'Browse packages')}
                </Button>
              )
            }
          />
        </section>
      )}
    </>
  )
}
