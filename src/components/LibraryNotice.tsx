import { CircleAlert, LoaderCircle, Search } from 'lucide-react'
import { usePilot } from '../lib/context.ts'
import type { Matches } from '../lib/managers/model.ts'
import type { Connection } from '../lib/managers/useLibrary.ts'
import { Button } from './Base.tsx'

export function LibraryNotice({
  scope,
  online,
  results,
  errors,
  loading,
  submitted,
  term,
}: {
  scope: Connection[]
  online: Connection[]
  results: Matches[]
  errors: string[]
  loading: boolean
  submitted: boolean
  term: string
}) {
  const { t, refresh, go, searchOnline, view } = usePilot()
  const failures = scope.flatMap(({ error, manager, ready, inventory }) =>
    !ready
      ? [`${manager.name} · ${t('运行环境不可用', 'Runtime unavailable')}`]
      : error
        ? [`${manager.name} · ${error}`]
        : view === 'updates' && inventory?.warning
          ? [`${manager.name} · ${inventory.warning}`]
          : [],
  )
  const checking = scope
    .filter((c) => c.pending)
    .map((c) => c.manager.name)
    .join(', ')
  const ignored = results.reduce((sum, result) => sum + (result.ignored ?? 0), 0)
  const limited = results.some((result) => result.limited)
  const notice = failures.length
    ? failures.join(' · ')
    : errors.length
      ? errors.join(' · ')
      : checking
        ? t(`正在读取 ${checking} 的软件包…`, `Reading packages from ${checking}…`)
        : loading
          ? t('正在查询在线软件源…', 'Searching online sources…')
          : limited
            ? t('未显示全部结果，请缩小搜索范围。', 'Some results were omitted. Refine your search.')
            : ignored
              ? t(`已跳过 ${ignored} 条不完整结果`, `Skipped ${ignored} incomplete results`)
              : online.length && term && !submitted
                ? t(
                    '正在匹配本地软件，按 Enter 搜索在线软件源',
                    'Local matches. Press Enter to search online.',
                  )
                : submitted && online.length
                  ? t(`已搜索 ${online.length} 个在线来源`, `Searched ${online.length} online source(s)`)
                  : ''
  if (!notice) return null
  const failed = failures.length || errors.length
  return (
    <div className={`library-notice${failed ? ' failed' : ''}`} role="status">
      {failed ? (
        <CircleAlert size={14} />
      ) : checking || loading ? (
        <LoaderCircle className="spin" size={14} />
      ) : (
        <Search size={14} />
      )}
      <span title={notice}>{notice}</span>
      {!!failed && (
        <Button kind="quiet" onClick={failures.length ? refresh : searchOnline}>
          {t('重试', 'Retry')}
        </Button>
      )}
      {!!failures.length && (
        <Button kind="quiet" onClick={() => go('settings', { section: 'package-managers' })}>
          {t('设置', 'Settings')}
        </Button>
      )}
    </div>
  )
}
