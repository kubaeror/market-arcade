import { Filter, RefreshCw } from 'lucide-react'

import { PageHeader } from '../layout/PageHeader'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'

export function ScreenerHero({
  marketCount,
  consensusCount,
  fetchedAt,
  isFetching,
  onRefresh,
}: {
  marketCount: number
  consensusCount: number
  fetchedAt: number
  isFetching: boolean
  onRefresh: () => void
}) {
  return (
    <PageHeader
      hero
      icon={<Filter className="size-5" aria-hidden />}
      eyebrow="Market / VAULT730 Screener"
      title="Screen the whole catalog on your own terms."
      subtitle="Configurable columns, AND/OR conditions over discounts, spreads, demand, Vault intake, momentum and analyst consensus. Save named screens per profile with in-app new-match alerts evaluated on poll, then send selected rows to the basket or a ladder ticket."
      badges={
        <>
          <Badge tone="info" mono>
            {marketCount} SKUs
          </Badge>
          <Badge tone="lavender" mono>
            {consensusCount} consensus rows
          </Badge>
          <Badge tone="neutral">Read-only query layer · server-computed values</Badge>
          {fetchedAt > 0 && (
            <span className="num text-micro text-text3">snapshot world ms {fetchedAt}</span>
          )}
        </>
      }
      actions={
        <Button
          variant="secondary"
          size="sm"
          onClick={() => void onRefresh()}
          loading={isFetching}
          leftIcon={<RefreshCw className="size-3.5" />}
        >
          Refresh data
        </Button>
      }
    />
  )
}
