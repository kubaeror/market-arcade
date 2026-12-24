import type { ReactNode } from 'react'

import { cn } from '../../lib/cn'

export interface CatalogToolbarProps {
  title?: ReactNode
  subtitle?: ReactNode
  eyebrow?: ReactNode
  meta?: ReactNode
  actions?: ReactNode
  chips?: ReactNode
  className?: string
}

/**
 * Shared catalog toolbar shell: title/meta + sort/view/action cluster, with an
 * optional active-filter chip row underneath. Used by Market, Vault and
 * future venue toolbars.
 */
export function CatalogToolbar({
  title,
  subtitle,
  eyebrow,
  meta,
  actions,
  chips,
  className,
}: CatalogToolbarProps) {
  return (
    <div className={cn('space-y-3', className)}>
      <div className="flex flex-col gap-3 xl:flex-row xl:items-end xl:justify-between">
        <div className="min-w-0">
          {eyebrow && <p className="micro-label mb-1 text-text3">{eyebrow}</p>}
          {title && (
            <h2 className="font-display text-lg leading-tight font-semibold tracking-tight text-text">
              {title}
            </h2>
          )}
          {(subtitle || meta) && (
            <p className="mt-1 text-xs text-text2">
              {meta}
              {meta && subtitle ? ' · ' : null}
              {subtitle}
            </p>
          )}
        </div>
        {actions && <div className="flex flex-wrap items-center gap-2">{actions}</div>}
      </div>
      {chips}
    </div>
  )
}
