import {
  ArrowDownToLine,
  CheckCircle2,
  CircleAlert,
  Copy,
  Download,
  History,
  Hourglass,
  ListRestart,
  LoaderCircle,
  PackageOpen,
  RotateCw,
  Square,
  SquareTerminal,
  Trash2,
  XCircle,
} from 'lucide-react'
import { useLayoutEffect, useRef, useState } from 'react'
import { Button, Empty, Segment, Tool } from '../components/Base.tsx'
import { Toolbar } from '../components/Chrome.tsx'
import { PackageIcon } from '../components/Icon.tsx'
import { active, bytes, clock, command, phaseName, requestName, targetName } from '../lib/catalog.ts'
import { usePilot } from '../lib/context.ts'
import { owner } from '../lib/managers/index.ts'
import type { Task } from '../lib/types.ts'

function PhaseIcon({ task }: { task: Task }) {
  const Icon =
    task.phase === 'succeeded'
      ? CheckCircle2
      : task.phase === 'failed'
        ? CircleAlert
        : task.phase === 'queued'
          ? Hourglass
          : task.phase === 'cancelled'
            ? XCircle
            : LoaderCircle
  return <Icon size={16} className={active(task) && task.phase !== 'queued' ? 'spin' : ''} />
}
function TaskOutput({ text }: { text: string }) {
  const { t, copy } = usePilot()
  const terminal = useRef<HTMLPreElement>(null)
  const [following, follow] = useState(true)
  useLayoutEffect(() => {
    const el = terminal.current
    if (!el || !text || !following) return
    const selection = window.getSelection()
    if (selection && !selection.isCollapsed && el.contains(selection.anchorNode)) return
    el.scrollTop = el.scrollHeight
  }, [text, following])
  return (
    <>
      <div className="log-title">
        <SquareTerminal size={18} />
        {t('命令输出', 'Command output')}
        <span className="flex-gap" />
        {!following && (
          <Tool
            label={t('回到最新输出', 'Jump to latest output')}
            icon={ArrowDownToLine}
            kind="quiet"
            onClick={() => {
              const el = terminal.current
              if (el) el.scrollTop = el.scrollHeight
              follow(true)
            }}
          />
        )}
        <Tool
          label={t('复制日志', 'Copy log')}
          icon={Copy}
          kind="quiet"
          disabled={!text}
          onClick={() => copy(text)}
        />
      </div>
      <pre
        className="terminal"
        ref={terminal}
        onScroll={(event) => {
          const { scrollTop, scrollHeight, clientHeight } = event.currentTarget
          follow(scrollHeight - scrollTop - clientHeight <= 12)
        }}
      >
        {text || t('等待执行…', 'Waiting…')}
      </pre>
    </>
  )
}
export function Tasks({ initialTask }: { initialTask?: number }) {
  const { t, go, jobs, submit, client, query, cancel, fail, library } = usePilot()
  // A link to a particular task keeps its log visible when it finishes.
  const [filter, view] = useState(initialTask == null ? 'active' : 'all')
  const [selected, select] = useState(initialTask)
  const count = jobs.filter(active).length
  const idle = filter === 'active' && count === 0 && jobs.length > 0
  const list = jobs.filter((task) => {
    if ((filter === 'active' && !active(task)) || (filter === 'failed' && task.phase !== 'failed'))
      return false
    return [
      targetName(task.request, t),
      owner(task.request).name,
      command(task.request),
      requestName(task.request, t),
      task.error,
    ]
      .join(' ')
      .toLowerCase()
      .includes(query.trim().toLowerCase())
  })
  const job =
    list.find((j) => j.id === selected) ?? list.find((j) => active(j) && j.phase !== 'queued') ?? list[0]
  const p = job?.progress
  const retry = (task: Task) => submit([task.request])
  const commands = job?.logs.join('\n') || ''
  return (
    <>
      <Toolbar>
        <Segment label={t('任务筛选', 'Task filters')}>
          {[
            ['active', t('进行中', 'Active')],
            ['all', t('全部', 'All')],
            ['failed', t('失败', 'Failed')],
          ].map(([key, name]) => (
            <Button key={key} selected={filter === key} onClick={() => view(key)}>
              {name}
            </Button>
          ))}
        </Segment>
        <Tool
          icon={Trash2}
          label={t('清空已结束的任务记录', 'Clear finished tasks')}
          disabled={!jobs.some((j) => !active(j))}
          onClick={() => void client.clearHistory().catch(fail)}
        />
      </Toolbar>
      <section className="workspace surface tasks-workspace">
        <div className="task-queue">
          <div className="page-head">
            <h2>{t('任务队列', 'Task queue')}</h2>
            <small>
              {count} {t('项进行中', 'active')}
            </small>
          </div>
          {!list.length ? (
            <Empty
              icon={History}
              title={
                idle
                  ? t('没有进行中的任务', 'No active tasks')
                  : jobs.length
                    ? t('没有匹配的任务', 'No matching tasks')
                    : t('暂无任务', 'No tasks yet')
              }
              note={
                jobs.length
                  ? undefined
                  : t(
                      '本次会话的安装、更新和维护记录会显示在这里。',
                      'Installs, updates and maintenance from this session will appear here.',
                    )
              }
              action={
                idle ? (
                  <Button icon={History} onClick={() => view('all')}>
                    {t('查看全部任务', 'View all tasks')} ({jobs.length})
                  </Button>
                ) : !jobs.length ? (
                  <Button icon={PackageOpen} onClick={() => go('packages', { view: 'catalog' })}>
                    {t('浏览软件包', 'Browse packages')}
                  </Button>
                ) : undefined
              }
            />
          ) : (
            <div className="scroller task-list">
              {list.map((task) => (
                <button
                  key={task.id}
                  type="button"
                  className={`task-tile${task.id === job?.id ? ' selected' : ''}`}
                  onClick={() => select(task.id)}
                >
                  {'id' in task.request ? (
                    <PackageIcon
                      size={26}
                      name={
                        owner(task.request).icon?.(task.request.id) ??
                        task.request.id.split('/').pop()?.replace('@global', '') ??
                        ''
                      }
                    />
                  ) : (
                    <ListRestart size={24} />
                  )}
                  <div>
                    <b>{targetName(task.request, t)}</b>
                    <small>
                      {owner(task.request).name} · {requestName(task.request, t)} · {clock(task.created)}
                    </small>
                  </div>
                  <span className={`phase ${task.phase}`}>
                    <PhaseIcon task={task} />
                    {phaseName(task.phase, t)}
                  </span>
                </button>
              ))}
            </div>
          )}
        </div>
        {job ? (
          <div className="task-detail scroller">
            <div className="page-head">
              <h2>
                {owner(job.request).name} · {requestName(job.request, t)} · {targetName(job.request, t)}
              </h2>
              <div className="flex-gap" />
              {active(job) ? (
                <Button disabled={job.phase === 'cancelling'} icon={Square} onClick={() => cancel(job)}>
                  {t('取消任务', 'Cancel task')}
                </Button>
              ) : (
                (job.phase === 'failed' || job.phase === 'cancelled') && (
                  <Button
                    icon={RotateCw}
                    disabled={!library.isReady(owner(job.request).id)}
                    onClick={() => retry(job)}
                  >
                    {t('重试', 'Retry')}
                  </Button>
                )
              )}
            </div>
            <div className="job-summary">
              <span className={`phase ${job.phase}`}>
                <PhaseIcon task={job} />
                {phaseName(job.phase, t)}
              </span>
              {job.started && (
                <span>
                  {t('开始', 'Started')} {clock(job.started)}
                </span>
              )}
              {job.finished && (
                <span>
                  {t('结束', 'Finished')} {clock(job.finished)}
                </span>
              )}
              {job.started && job.finished && (
                <span>{((job.finished - job.started) / 1000).toFixed(1)} s</span>
              )}
            </div>
            {!!job.downloads?.length && (
              <div className="download-progress">
                <div>
                  <Download size={16} />
                  {p && (
                    <span>
                      {bytes(p.downloaded)} {p.total ? ` / ${bytes(p.total)}` : ''}
                    </span>
                  )}
                  <span className="flex-gap" />
                  <Button kind="quiet" onClick={() => go('downloads', { taskId: job.id })}>
                    {t('查看下载详情', 'Download details')}
                  </Button>
                </div>
                {job.phase === 'downloading' && p && (
                  <progress
                    aria-label={t('下载进度', 'Download progress')}
                    max={p.total || 1}
                    value={p.total ? p.downloaded : undefined}
                  />
                )}
              </div>
            )}
            {job.error && (
              <div className="inline-alert">
                <CircleAlert size={16} />
                {job.error}
              </div>
            )}
            <TaskOutput key={job.id} text={commands} />
          </div>
        ) : (
          <Empty
            icon={SquareTerminal}
            title={t('任务详情', 'Task details')}
            note={t(
              '选中任务查看下载进度、执行结果和命令输出。',
              'Select a task for progress, results and command output.',
            )}
          />
        )}
      </section>
    </>
  )
}
