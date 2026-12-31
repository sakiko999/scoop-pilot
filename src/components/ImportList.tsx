import { FileUp } from 'lucide-react'
import { useMemo, useState } from 'react'
import { usePilot } from '../lib/context.ts'
import { planImport, type Scoopfile, type Skipped } from '../lib/scoopfile.ts'
import type { Request } from '../lib/types.ts'
import { Button, CheckBox, Modal } from './Base.tsx'
import { PackageIcon } from './Icon.tsx'

export function ImportList({
  file,
  name,
  close,
  install,
  busy,
}: {
  file: Scoopfile
  name: string
  close: () => void
  install: (requests: Request[]) => void
  busy: boolean
}) {
  const { t, catalog, client, library } = usePilot()
  const inventory = library.provider('scoopfile')?.inventory
  const actions = useMemo(() => {
    const installable = new Map<string, Request>()
    for (const item of inventory?.packages ?? []) {
      if (item.actions.install) installable.set(item.id, item.actions.install)
    }
    return installable
  }, [inventory])
  const list = useMemo(
    () =>
      planImport(file, catalog).map((row) =>
        row.id && !actions.has(row.id) ? { ...row, id: undefined, reason: 'unavailable' as const } : row,
      ),
    [file, catalog, actions],
  )
  const ids = list.flatMap((row) => (row.id ? [row.id] : []))
  const [checked, setChecked] = useState(() => new Set(ids))
  const selected = ids.flatMap((id) => (checked.has(id) ? (actions.get(id) ?? []) : []))
  const skipped = list.length - ids.length
  const reason: Record<Skipped, string> = {
    unknown: t('本地无匹配软件源', 'No matching bucket'),
    different: t('软件源地址不符', 'Different source'),
    installed: t('已安装', 'Installed'),
    held: t('版本已锁定', 'Held version'),
    global: t('全局安装', 'Global install'),
    arch: t('架构不符', 'Different architecture'),
    repeated: t('重复项', 'Duplicate'),
    unavailable: t('本地无可用版本', 'Unavailable'),
  }
  const toggle = (id: string) => {
    const next = new Set(checked)
    if (!next.delete(id)) next.add(id)
    setChecked(next)
  }
  return (
    <Modal
      title={t('导入 Scoopfile', 'Import Scoopfile')}
      icon={FileUp}
      wide
      onClose={close}
      actions={
        <>
          <Button onClick={close}>{t('取消', 'Cancel')}</Button>
          <Button
            kind="primary"
            busy={busy}
            disabled={!selected.length}
            onClick={() => install(selected)}
          >
            {t('安装所选', 'Install selected')} ({selected.length})
          </Button>
        </>
      }
    >
      <p>
        {t(
          '仅从本地已有的软件源补装下列软件，使用右侧列出的可用版本。不会添加软件源或更改配置。',
          'Install missing apps from existing local buckets at the versions shown on the right. Buckets and configuration remain unchanged.',
        )}
      </p>
      <div className="import-summary">
        <CheckBox
          checked={!!ids.length && ids.length === selected.length}
          mixed={selected.length > 0 && selected.length < ids.length}
          disabled={!ids.length}
          label={t('选择全部可安装项', 'Select all available')}
          toggle={() => setChecked(new Set(selected.length === ids.length ? [] : ids))}
        />
        <strong title={name}>{name}</strong>
        <small>
          {t(
            `可安装 ${ids.length} 项 · 跳过 ${skipped} 项`,
            `${ids.length} available · ${skipped} skipped`,
          )}
        </small>
      </div>
      <div className="import-list">
        {list.map(({ id, name, version, reason: why, line, latest }) => (
          <div className="import-entry" key={line}>
            <CheckBox
              label={t('选择 ', 'Select ') + (id ?? name)}
              checked={!!id && checked.has(id)}
              disabled={!id}
              toggle={() => id && toggle(id)}
            />
            <PackageIcon name={name} />
            <b title={id ?? name}>{id ?? name}</b>
            {why ? (
              <small>{reason[why]}</small>
            ) : (
              <span>
                {version !== latest && <small>{version} → </small>}
                {latest}
              </span>
            )}
          </div>
        ))}
      </div>
      <small>
        {client.mode.demo
          ? t('交互预览不会更改本机文件。', 'Preview leaves the system unchanged.')
          : t(
              '软件包可能执行安装脚本。请仅选择你信任的软件。',
              'Packages can run installation scripts. Only choose apps you trust.',
            )}
      </small>
    </Modal>
  )
}
