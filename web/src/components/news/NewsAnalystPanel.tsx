import { Link } from 'react-router-dom'
import { ArrowRight, BarChart3 } from 'lucide-react'

import type { ConsensusSnapshot, SentimentResponse } from '../../api/types'
import { formatPercentBps, formatUsd } from '../../lib/format'
import { Panel } from '../ui/Card'
import { Table, TBody, TD, TH, THead, TR } from '../ui/Table'
import { ProgressBar } from '../ui/ProgressBar'
import { SkeletonRows } from '../ui/Skeleton'
import { ChangeBadge } from '../ui/Usd'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { itemDisplayName } from '../../lib/skuDisplay'

export function NewsAnalystPanel({
  loading,
  sentiment,
  consensusMovers,
}: {
  loading: boolean
  sentiment: SentimentResponse | undefined
  consensusMovers: ConsensusSnapshot[]
}) {
  const lookup = useSkuLookup(consensusMovers.map((row) => row.sku))
  return (
    <Panel
      title="Analyst Desk"
      subtitle="Consensus targets & daily sentiment poll"
      icon={<BarChart3 className="size-4" aria-hidden />}
      tone="lavender-dim"
      action={
        <Link
          to="/portfolio?tab=analyst"
          className="inline-flex items-center gap-1 text-micro text-lavender-dim hover:underline"
        >
          Full desk <ArrowRight className="size-3" aria-hidden />
        </Link>
      }
    >
      {loading && !sentiment ? (
        <SkeletonRows rows={5} label="Loading analyst desk…" />
      ) : (
        <div className="space-y-3">
          {sentiment && (
            <div className="rounded-card border border-line bg-bg/40 p-3">
              <div className="flex items-center justify-between gap-2 text-micro">
                <span className="font-display font-semibold text-text2">Sentiment Poll</span>
                <span className="num text-text3">
                  {sentiment.sample_size} firms · day {sentiment.day}
                </span>
              </div>
              <div className="mt-2 space-y-1.5">
                <SentimentBar label="Bullish" bps={sentiment.bullish_bps} tone="profit" />
                <SentimentBar label="Bearish" bps={sentiment.bearish_bps} tone="loss" />
                <SentimentBar label="Neutral" bps={sentiment.neutral_bps} tone="lavender-dim" />
              </div>
            </div>
          )}
          {consensusMovers.length > 0 ? (
            <Table className="text-micro">
              <THead>
                <TR>
                  <TH className="py-1.5 pr-2 font-medium">Item</TH>
                  <TH className="px-2 py-1.5 text-right font-medium">Target</TH>
                  <TH className="px-2 py-1.5 text-right font-medium">Expected</TH>
                  <TH className="py-1.5 pl-2 text-right font-medium">Bullish</TH>
                </TR>
              </THead>
              <TBody>
                {consensusMovers.map((row) => (
                  <TR key={row.sku}>
                    <TD className="max-w-[130px] truncate py-1.5 pr-2">
                      <Link
                        to={`/market/${encodeURIComponent(row.sku)}`}
                        className="text-text hover:text-lavender-dim"
                        title={`${itemDisplayName({ name: lookup.get(row.sku)?.name, sku: row.sku })} · ${row.sku}`}
                      >
                        {itemDisplayName({ name: lookup.get(row.sku)?.name, sku: row.sku })}
                      </Link>
                    </TD>
                    <TD className="num px-2 py-1.5 text-right text-text2">
                      {formatUsd(row.median_target_cents)}
                    </TD>
                    <TD className="px-2 py-1.5 text-right">
                      <ChangeBadge bps={row.expected_change_bps} compact />
                    </TD>
                    <TD className="num py-1.5 pl-2 text-right text-text2">
                      {formatPercentBps(row.bullish_bps, { signed: false, decimals: 0 })}
                    </TD>
                  </TR>
                ))}
              </TBody>
            </Table>
          ) : (
            <p className="text-micro text-text3">
              Analyst consensus appears once the first day boundary runs.
            </p>
          )}
        </div>
      )}
    </Panel>
  )
}

function SentimentBar({
  label,
  bps,
  tone,
}: {
  label: string
  bps: number
  tone: 'profit' | 'loss' | 'lavender-dim'
}) {
  return (
    <div className="flex items-center gap-2 text-micro">
      <span className="w-12 shrink-0 text-text3">{label}</span>
      <ProgressBar value={bps} max={10_000} tone={tone} size="xs" className="flex-1" />
      <span className="num w-11 shrink-0 text-right text-text2">
        {formatPercentBps(bps, { signed: false, decimals: 1 })}
      </span>
    </div>
  )
}
