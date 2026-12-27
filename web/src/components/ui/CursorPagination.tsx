import { ChevronLeft, ChevronRight } from 'lucide-react'

import { computeTotalPages } from '../../lib/cursorPagination'
import { Button } from './Button'

export interface CursorPaginationProps {
  page: number
  total: number
  pageSize: number
  hasNext: boolean
  hasPrevious: boolean
  onNext: () => void
  onPrevious: () => void
  disabled?: boolean
  itemLabel?: string
  ariaLabel?: string
}

/**
 * Shared cursor pagination controls: previous/next only (server-provided
 * forward cursors with a client cursor stack), bounded status copy.
 */
export function CursorPagination({
  page,
  total,
  pageSize,
  hasNext,
  hasPrevious,
  onNext,
  onPrevious,
  disabled = false,
  itemLabel = 'agents',
  ariaLabel = 'Pagination',
}: CursorPaginationProps) {
  if (total <= 0) {
    return null
  }
  const totalPages = computeTotalPages(total, pageSize)
  return (
    <nav
      aria-label={ariaLabel}
      className="flex flex-wrap items-center justify-between gap-3 border-t border-line px-4 py-3"
    >
      <p className="num text-micro text-text3">
        {`Page ${page} of ${totalPages} · ${total.toLocaleString('en-US')} ${itemLabel} · ${pageSize} per page`}
      </p>
      <div className="flex items-center gap-2">
        <Button
          variant="secondary"
          size="sm"
          onClick={onPrevious}
          disabled={disabled || !hasPrevious}
          leftIcon={<ChevronLeft className="size-3.5" aria-hidden />}
        >
          Previous page
        </Button>
        <Button
          variant="secondary"
          size="sm"
          onClick={onNext}
          disabled={disabled || !hasNext}
          rightIcon={<ChevronRight className="size-3.5" aria-hidden />}
        >
          Next page
        </Button>
      </div>
    </nav>
  )
}
