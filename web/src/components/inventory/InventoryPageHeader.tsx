import { Package } from 'lucide-react'

import type { InventoryResponse } from '../../api/types'
import type { InventoryViewFilters } from '../../lib/inventoryFilters'
import { formatUsd } from '../../lib/format'
import { PageHeader } from '../layout/PageHeader'
import { Badge } from '../ui/Badge'

/** Inventory title + live count/value summary line. */
export function InventoryPageHeader({
  data,
  filters,
  filteredCount,
  summary,
  fetching,
}: {
  data: InventoryResponse | undefined
  filters: InventoryViewFilters
  filteredCount: number
  summary: { totalUnits: number; totalValueCents: number }
  fetching: boolean
}) {
  const lockerName = filters.lockerId
    ? data?.lockers?.find((locker) => locker.id === filters.lockerId)?.name ?? filters.lockerId
    : null
  return (
    <PageHeader
      icon={<Package className="size-5" aria-hidden />}
      eyebrow="Inventory · Stacks · instances · storage"
      title="Inventory"
      testId="inventory-header"
      ariaLabel="Inventory overview"
      badges={
        <>
          {fetching && (
            <Badge tone="info" dot>
              Syncing valuations…
            </Badge>
          )}
          {lockerName && <Badge tone="lavender">Locker · {lockerName}</Badge>}
        </>
      }
      subtitle={
        data ? (
          <>
            <span className="num font-semibold text-text">{filteredCount}</span> entr
            {filteredCount === 1 ? 'y' : 'ies'} shown ·{' '}
            <span className="num">{summary.totalUnits}</span> units · FVM{' '}
            <span className="num text-lavender">{formatUsd(summary.totalValueCents)}</span>
          </>
        ) : (
          'Every stack, bundle and unique instance you own — grouped, sortable and ready for vault, market and crafting actions.'
        )
      }
    />
  )
}
