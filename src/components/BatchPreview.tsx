import { ArrowRight, CodeXml } from 'lucide-react'
import { useState } from 'react'
import { command } from '../lib/catalog.ts'
import { usePilot } from '../lib/context.ts'
import type { ManagedPackage } from '../lib/managers/model.ts'
import type { Request } from '../lib/types.ts'
import { Button } from './Base.tsx'
import { PackageIcon } from './Icon.tsx'

// Keep the snapshot the user selected, even when a refresh completes while
// the dialog is open. The native queue revalidates all requests on submit.
export function BatchPreview({ items, requests }: { items: ManagedPackage[]; requests: Request[] }) {
  const { t } = usePilot()
  const [expanded, expand] = useState(false)
  return (
    <>
      <div className="confirm-list package-review" id="batch-preview">
        {items.map((item, index) => {
          const req = requests[index]
          const update = item.actions.update?.kind === req.kind
          return (
            <div className="review-package" key={item.key}>
              <div className="review-summary">
                <PackageIcon name={item.icon} size={22} />
                <div className="review-name">
                  <b>{item.name}</b>
                  {item.id !== item.name && <small>{item.id}</small>}
                </div>
                <span className="manager-tag" data-manager={item.manager.id}>
                  {item.manager.name}
                </span>
                <span className="review-version">
                  {item.installed?.version ?? item.latest}
                  {update && (
                    <>
                      <ArrowRight size={13} />
                      <strong>{item.latest}</strong>
                    </>
                  )}
                </span>
              </div>
              {req.source && (
                <small className="review-path">
                  {req.source.name} · {req.source.url}
                </small>
              )}
              {item.instance && (
                <small className="review-path">{item.installed?.location ?? item.instance.root}</small>
              )}
              <code hidden={!expanded}>{command(req)}</code>
            </div>
          )
        })}
      </div>
      <div className="review-tools">
        <Button
          kind="quiet"
          icon={CodeXml}
          aria-expanded={expanded}
          aria-controls="batch-preview"
          onClick={() => expand(!expanded)}
        >
          {expanded ? t('收起命令', 'Hide commands') : t('查看执行命令', 'Show commands')}
        </Button>
      </div>
    </>
  )
}
