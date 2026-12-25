import type { ReactNode } from 'react'
import { AlertCircle, Inbox, RefreshCw, WifiOff } from 'lucide-react'

import { apiErrorCode, errorMessage } from '../../api/client'
import { cn } from '../../lib/cn'
import { Button } from './Button'
import { SkeletonGrid } from './Skeleton'

export interface EmptyStateProps {
  title: string
  description?: ReactNode
  icon?: ReactNode
  action?: ReactNode
  className?: string
}

export function EmptyState({ title, description, icon, action, className }: EmptyStateProps) {
  return (
    <div
      className={cn(
        'flex flex-col items-center justify-center rounded-panel border border-dashed border-line-strong bg-surface/50 px-6 py-12 text-center',
        className,
      )}
    >
      <div className="mb-3 flex size-11 items-center justify-center rounded-full border border-line bg-raised text-text3">
        {icon ?? <Inbox className="size-5" />}
      </div>
      <h3 className="font-display text-sm font-semibold text-text">{title}</h3>
      {description && (
        <p className="mt-1.5 max-w-sm text-xs leading-relaxed text-text2">{description}</p>
      )}
      {action && <div className="mt-4">{action}</div>}
    </div>
  )
}

export interface ErrorStateProps {
  error: unknown
  title?: string
  onRetry?: () => void
  className?: string
  compact?: boolean
}

export function ErrorState({ error, title, onRetry, className, compact = false }: ErrorStateProps) {
  const code = apiErrorCode(error)
  const offline = code === 'network_error'
  return (
    <div
      role="alert"
      className={cn(
        'flex flex-col items-center justify-center rounded-panel border border-loss/25 bg-loss/5 px-6 text-center',
        compact ? 'py-6' : 'py-12',
        className,
      )}
    >
      <div className="mb-3 flex size-11 items-center justify-center rounded-full border border-loss/30 bg-loss/10 text-loss">
        {offline ? <WifiOff className="size-5" /> : <AlertCircle className="size-5" />}
      </div>
      <h3 className="font-display text-sm font-semibold text-text">
        {title ?? (offline ? 'Server unavailable' : 'Could not load this view')}
      </h3>
      <p className="mt-1.5 max-w-md text-xs leading-relaxed text-text2">{errorMessage(error)}</p>
      {code && (
        <details className="mt-2 text-micro text-text3">
          <summary className="cursor-pointer select-none hover:text-text2">Error details</summary>
          <code className="num mt-1 inline-block rounded bg-black/30 px-1.5 py-0.5">
            {code}
          </code>
        </details>
      )}
      {onRetry && (
        <Button
          variant="secondary"
          size="sm"
          className="mt-4"
          onClick={onRetry}
          leftIcon={<RefreshCw className="size-3.5" />}
        >
          Try again
        </Button>
      )}
    </div>
  )
}

export function InlineError({ error, onRetry }: { error: unknown; onRetry?: () => void }) {
  return (
    <div
      role="alert"
      className="flex items-start justify-between gap-3 rounded-control border border-loss/30 bg-loss/8 px-3 py-2 text-xs text-loss"
    >
      <span className="leading-snug">{errorMessage(error)}</span>
      {onRetry && (
        <button type="button" onClick={onRetry} className="shrink-0 font-semibold underline">
          Retry
        </button>
      )}
    </div>
  )
}

export interface PageLoadingStateProps {
  label?: string
  count?: number
  /** Use the compact SkinCard skeleton geometry. */
  variant?: 'default' | 'skin'
}

/** In-page loading grid with status semantics; keeps the shell visible. */
export function PageLoadingState({ label = 'Loading catalog…', count = 12, variant = 'skin' }: PageLoadingStateProps) {
  return <SkeletonGrid count={count} label={label} variant={variant} />
}

/** Compact empty state for picker/search result lists. */
export function InlineEmpty({
  children,
  icon,
  action,
  className,
}: {
  children: ReactNode
  icon?: React.ReactNode
  action?: React.ReactNode
  className?: string
}) {
  return (
    <div
      className={cn(
        'flex flex-wrap items-center justify-center gap-1.5 px-3 py-3 text-center text-xs text-text3',
        className,
      )}
    >
      {icon}
      <span>{children}</span>
      {action}
    </div>
  )
}
