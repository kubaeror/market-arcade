import { useState } from 'react'

import { normalizeCursor } from '../lib/cursorPagination'

interface PagerState {
  resetKey: string
  cursors: Array<string | undefined>
  pageIndex: number
}

export interface CursorPager {
  page: number
  pageIndex: number
  cursor: string | undefined
  hasPrevious: boolean
  goNext: (nextCursor: string | null | undefined) => void
  goPrevious: () => void
}

/**
 * Cursor stack for forward-only server pagination. When `resetKey` changes
 * (search/filter params), the pager synchronously returns to page one instead
 * of replaying an old cursor with the new filters.
 */
export function useCursorPager(resetKey: string): CursorPager {
  const [state, setState] = useState<PagerState>({
    resetKey,
    cursors: [undefined],
    pageIndex: 0,
  })
  let current = state
  if (state.resetKey !== resetKey) {
    current = { resetKey, cursors: [undefined], pageIndex: 0 }
    setState(current)
  }

  const cursor = current.cursors[current.pageIndex]

  const goNext = (nextCursor: string | null | undefined) => {
    const safeCursor = normalizeCursor(nextCursor)
    if (!safeCursor) {
      return
    }
    setState((previous) => {
      const base = previous.resetKey === resetKey ? previous : current
      if (base.cursors[base.pageIndex] === safeCursor) {
        return base
      }
      const cursors = [...base.cursors.slice(0, base.pageIndex + 1), safeCursor]
      return { resetKey, cursors, pageIndex: base.pageIndex + 1 }
    })
  }

  const goPrevious = () => {
    setState((previous) => {
      const base = previous.resetKey === resetKey ? previous : current
      if (base.pageIndex <= 0) {
        return base
      }
      return { ...base, pageIndex: base.pageIndex - 1 }
    })
  }

  return {
    page: current.pageIndex + 1,
    pageIndex: current.pageIndex,
    cursor,
    hasPrevious: current.pageIndex > 0,
    goNext,
    goPrevious,
  }
}
