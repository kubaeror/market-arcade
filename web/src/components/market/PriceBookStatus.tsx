import { useId, useState } from 'react'
import { AlertTriangle, Loader2, RefreshCw } from 'lucide-react'

import { errorMessage } from '../../api/client'
import type { MarketDataStatusResponse } from '../../api/types'
import { useMarketDataStatus } from '../../hooks/queries'
import { Button } from '../ui/Button'
import { PriceBookStatusDetails } from './PriceBookStatusDetails'
import { PriceBookStatusHeader } from './PriceBookStatusHeader'
import { derivePriceBookStatusView, sectionClasses } from './priceBookStatusModel'
import { ShellIcon } from './priceBookStatusParts'

function StatusContent({ data }: { data: MarketDataStatusResponse }) {
  const [expanded, setExpanded] = useState(false)
  const detailsId = useId()
  const view = derivePriceBookStatusView(data)

  return (
    <section
      aria-label="Reference data status"
      data-testid="pricebook-status"
      className={sectionClasses()}
    >
      <PriceBookStatusHeader
        data={data}
        view={view}
        expanded={expanded}
        detailsId={detailsId}
        onToggleExpanded={() => setExpanded((value) => !value)}
      />

      {expanded && (
        <PriceBookStatusDetails data={data} view={view} detailsId={detailsId} />
      )}
    </section>
  )
}

/** Compact PriceBook/reference-data status bar shown on the Market page. */
export function PriceBookStatus() {
  const query = useMarketDataStatus()
  const data = query.data

  if (query.isLoading && !data) {
    return (
      <section
        aria-label="Reference data status"
        aria-busy="true"
        data-testid="pricebook-status"
        className={sectionClasses()}
      >
        <div className="flex items-center gap-2.5">
          <ShellIcon>
            <Loader2 className="size-3.5 animate-spin" />
          </ShellIcon>
          <span role="status" className="text-micro text-text2">
            Checking reference data…
          </span>
        </div>
      </section>
    )
  }

  if (query.isError && !data) {
    const message = errorMessage(query.error)
    return (
      <section
        aria-label="Reference data status"
        data-testid="pricebook-status"
        className={sectionClasses('border-warn/25 bg-warn/5')}
      >
        <div className="flex flex-wrap items-center gap-x-2.5 gap-y-1.5">
          <ShellIcon tone="warn">
            <AlertTriangle className="size-3.5" />
          </ShellIcon>
          <div className="flex min-w-0 flex-1 flex-wrap items-center gap-x-2 gap-y-0.5">
            <span role="status" className="text-micro font-medium text-text">
              Reference data status unavailable.
            </span>
            <span
              className="max-w-full truncate text-micro text-text3 sm:max-w-[420px]"
              title={message}
            >
              {message}
            </span>
          </div>
          <Button
            variant="secondary"
            size="xs"
            loading={query.isFetching}
            onClick={() => void query.refetch()}
            leftIcon={<RefreshCw className="size-3" aria-hidden />}
          >
            Retry
          </Button>
        </div>
      </section>
    )
  }

  if (!data) {
    return null
  }

  return <StatusContent data={data} />
}
