import { useState } from 'react'
import { CandlestickChart } from 'lucide-react'

import type { CandleInterval } from '../../api/types'
import { useMarketCandles } from '../../hooks/queries'
import { formatUsd } from '../../lib/format'
import { Panel } from '../ui/Card'
import { CandleChart } from '../ui/CandleChart'
import { Skeleton } from '../ui/Skeleton'
import { ErrorState } from '../ui/States'
import { Tabs } from '../ui/Tabs'

const INTERVALS: Array<{ id: CandleInterval; label: string }> = [
  { id: '5m', label: '5m' },
  { id: '1h', label: '1h' },
  { id: '1d', label: '1d' },
]

export function MarketChartPanel({
  sku,
  referencePriceCents,
}: {
  sku: string
  referencePriceCents: number
}) {
  const [interval, setInterval] = useState<CandleInterval>('5m')
  const query = useMarketCandles(sku, interval, 160)
  const data = query.data

  return (
    <Panel
      title="Price chart"
      subtitle="Server-aggregated OHLCV candles with simulated Steam reference line"
      icon={<CandlestickChart className="size-4" />}
      bodyClassName="p-3"
      action={
        <Tabs
          ariaLabel="Candle interval"
          variant="pills"
          size="sm"
          value={interval}
          onChange={(value) => setInterval(value as CandleInterval)}
          items={INTERVALS}
        />
      }
    >
      {query.isLoading ? (
        <Skeleton className="h-[300px] w-full rounded-xl" />
      ) : query.isError ? (
        <ErrorState error={query.error} onRetry={() => void query.refetch()} compact />
      ) : !data ? null : (
        <div className="space-y-2">
          <div className="flex flex-wrap items-center gap-x-4 gap-y-1 px-1 text-[11px] text-text3">
            <span className="num">
              Steam reference{' '}
              <span className="text-lavender-dim">{formatUsd(data.reference_price_cents)}</span>
            </span>
            <span className="num">
              FVM <span className="text-text2">{formatUsd(data.fvm_cents)}</span>
            </span>
            <span className="num">
              Candles <span className="text-text2">{data.items.length}</span>
            </span>
            <span className="num ml-auto">
              Tick <span className="text-text2">{Math.round(data.tick_ms / 60_000)}m</span>
            </span>
          </div>
          <CandleChart
            candles={data.items}
            referencePriceCents={data.reference_price_cents ?? referencePriceCents}
            height={300}
          />
        </div>
      )}
    </Panel>
  )
}
