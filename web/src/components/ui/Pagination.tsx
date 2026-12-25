import { ChevronLeft, ChevronRight, ChevronsLeft, ChevronsRight } from 'lucide-react'

import { cn } from '../../lib/cn'
import { clampPage } from '../../lib/pagination'
import { Button } from './Button'

export interface PaginationProps {
  page: number
  totalPages: number
  total?: number
  perPage?: number
  itemLabel?: string
  onPageChange: (page: number) => void
  disabled?: boolean
  ariaLabel?: string
  showFirstLast?: boolean
  showPrevNext?: boolean
  className?: string
}

/**
 * Shared catalog pagination: one status line (`Page x of y · total · per page`)
 * and configurable First/Previous/Next/Last controls with a single aria-label.
 */
export function Pagination({
  page,
  totalPages,
  total,
  perPage,
  itemLabel = 'SKUs',
  onPageChange,
  disabled = false,
  ariaLabel = 'Catalog pagination',
  showFirstLast = true,
  showPrevNext = true,
  className,
}: PaginationProps) {
  const max = Math.max(1, Math.floor(totalPages) || 1)
  const current = clampPage(page, max)
  if (max <= 1) {
    return null
  }
  const atStart = current <= 1
  const atEnd = current >= max
  const go = (next: number) => {
    const target = clampPage(next, max)
    if (!disabled && target !== current) {
      onPageChange(target)
    }
  }
  return (
    <nav
      aria-label={ariaLabel}
      className={cn(
        'flex flex-wrap items-center justify-between gap-3 rounded-card border border-line bg-surface px-3 py-2.5',
        className,
      )}
    >
      <p className="num text-micro text-text3">
        Page <span className="text-text2">{current}</span> of{' '}
        <span className="text-text2">{max}</span>
        {total != null && (
          <>
            {' '}· {total.toLocaleString('en-US')} {itemLabel}
          </>
        )}
        {perPage != null && <> · {perPage} per page</>}
      </p>
      <div className="flex items-center gap-1.5">
        {showFirstLast && (
          <Button
            variant="secondary"
            size="sm"
            aria-label="First page"
            disabled={disabled || atStart}
            onClick={() => go(1)}
            leftIcon={<ChevronsLeft className="size-3.5" aria-hidden />}
          >
            First
          </Button>
        )}
        {showPrevNext && (
          <Button
            variant="secondary"
            size="sm"
            aria-label="Previous page"
            disabled={disabled || atStart}
            onClick={() => go(current - 1)}
            leftIcon={<ChevronLeft className="size-3.5" aria-hidden />}
          >
            Previous
          </Button>
        )}
        <span className="num rounded-control border border-purple/45 bg-purple/20 px-2.5 py-1.5 text-xs font-semibold text-lavender">
          {current} / {max}
        </span>
        {showPrevNext && (
          <Button
            variant="secondary"
            size="sm"
            aria-label="Next page"
            disabled={disabled || atEnd}
            onClick={() => go(current + 1)}
            rightIcon={<ChevronRight className="size-3.5" aria-hidden />}
          >
            Next
          </Button>
        )}
        {showFirstLast && (
          <Button
            variant="secondary"
            size="sm"
            aria-label="Last page"
            disabled={disabled || atEnd}
            onClick={() => go(max)}
            rightIcon={<ChevronsRight className="size-3.5" aria-hidden />}
          >
            Last
          </Button>
        )}
      </div>
    </nav>
  )
}
