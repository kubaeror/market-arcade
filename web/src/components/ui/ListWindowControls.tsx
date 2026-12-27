import { Button } from './Button'

export interface ListWindowControlsProps {
  /** Number of currently rendered items. */
  visible: number
  /** Total available items (loaded pages or server total). */
  total: number
  /** Step size used for remaining-count copy. */
  step?: number
  /** Whether a load-more action is available. */
  hasMore: boolean
  /** Reveals the next window/page. */
  onShowMore: () => void
  /** Background fetch currently in flight (load-more disabled). */
  loadingMore?: boolean
  /** Whether displayed data is stale while refreshing. */
  stale?: boolean
  staleLabel?: string
  loadMoreLabel?: string
  itemLabel?: string
  ariaLabel?: string
}

/**
 * Shared accessible window/pagination footer with remaining-count status,
 * stale-refresh notice and bounded load-more action.
 */
export function ListWindowControls({
  visible,
  total,
  step,
  hasMore,
  onShowMore,
  loadingMore = false,
  stale = false,
  staleLabel = 'Refreshing — showing the last loaded data…',
  loadMoreLabel = 'Load more',
  itemLabel = 'items',
  ariaLabel = 'List pagination',
}: ListWindowControlsProps) {
  if (total <= 0 && visible <= 0) {
    return null
  }
  const safeVisible = Math.max(0, Math.min(visible, total > 0 ? total : visible))
  const remaining = Math.max(0, total - safeVisible)
  const stepCopy = step != null && step > 0 ? ` · ${step} per window` : ''
  return (
    <div className="flex flex-wrap items-center justify-between gap-2 border-t border-line px-3 py-2">
      <div className="space-y-0.5">
        <p className="num text-micro text-text3" aria-live="polite">
          {`Showing ${safeVisible} of ${total} ${itemLabel} · ${remaining} remaining`}
          {!hasMore && stepCopy ? stepCopy : ''}
        </p>
        {stale && (
          <p role="status" className="text-micro text-warn">
            {staleLabel}
          </p>
        )}
      </div>
      {hasMore && (
        <nav aria-label={ariaLabel}>
          <Button
            variant="secondary"
            size="sm"
            type="button"
            onClick={onShowMore}
            disabled={loadingMore}
            aria-busy={loadingMore}
            aria-label={loadMoreLabel}
          >
            {loadMoreLabel}
          </Button>
        </nav>
      )}
    </div>
  )
}
