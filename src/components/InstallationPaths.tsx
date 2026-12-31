import { Copy } from 'lucide-react'
import { usePilot } from '../lib/context.ts'
import type { GlobalInstance } from '../lib/types.ts'

export function InstallationPaths({
  instance,
  location,
}: {
  instance: GlobalInstance
  location?: string
}) {
  const { t, copy } = usePilot()
  const fields = [
    ...(location && location !== instance.root && location !== instance.bin
      ? [[t('安装位置', 'Package'), location]]
      : []),
    [t('全局目录', 'Global root'), instance.root],
    [t('命令目录', 'Bin directory'), instance.bin],
    ...(instance.registry ? [[t('软件源', 'Registry'), instance.registry]] : []),
  ]
  return (
    <span className="installation-paths">
      {fields.map(([label, path]) => (
        <button
          type="button"
          key={label}
          onClick={() => copy(path)}
          title={path}
          aria-label={t(`复制${label} ${path}`, `Copy ${label} ${path}`)}
        >
          <span>{label}</span>
          <code>{path}</code>
          <Copy size={12} />
        </button>
      ))}
    </span>
  )
}
