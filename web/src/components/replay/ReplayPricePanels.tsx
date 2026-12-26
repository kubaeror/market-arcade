import { Link } from 'react-router-dom'
import { Layers } from 'lucide-react'

import { formatUsd, formatWorldTime } from '../../lib/format'
import { resolveSkuName, type SkuNameSource } from '../../lib/itemNames'
import { LineChart } from '../ui/LineChart'
import { Panel } from '../ui/Card'
import { ErrorState } from '../ui/States'

export function ReplayPricePanels({
  activeSku,
  candleCount,
  chartData,
  cursor,
  candlesLoading,
  candlesFailed,
  candlesError,
  onRetryCandles,
  names,
}: {
  activeSku: string | null
  candleCount: number
  chartData: Array<{ t: number; v: number }>
  cursor: number
  candlesLoading: boolean
  candlesFailed: boolean
  candlesError: unknown
  onRetryCandles: () => void
  names?: SkuNameSource
}) {
  const activeSkuName = activeSku ? resolveSkuName(activeSku, names) : null
  return (
    <>
                    <Panel
                      title="Synced price candles (close)"
                      subtitle={
                        activeSku
                          ? `${activeSkuName} · ${candleCount} candles up to the cursor`
                          : 'Select an event with a related SKU to see price candles'
                      }
                      icon={<Layers className="size-4" aria-hidden />}
                      tone="lavender-dim"
                    >
                      {activeSku ? (
                        candlesFailed ? (
                          <ErrorState
                            error={candlesError}
                            title="Candles unavailable"
                            onRetry={onRetryCandles}
                            compact
                          />
                        ) : (
                          <LineChart
                            data={chartData}
                            height={250}
                            color="lavender"
                            markerT={cursor}
                            formatValue={(value) => formatUsd(value)}
                            formatTime={(value) => formatWorldTime(value)}
                            ariaLabel={`Replay price chart for ${activeSkuName} up to cursor ${formatWorldTime(cursor)}`}
                            emptyLabel={
                              candlesLoading
                                ? 'Loading stored candles…'
                                : 'No candles exist for this SKU at or before the cursor.'
                            }
                          />
                        )
                      ) : (
                        <p className="rounded-card border border-dashed border-line px-3 py-6 text-center text-xs text-text3">
                          This event has no related SKU. The tape, headline and order timeline is
                          still available below — pick a market-linked event to replay price candles.
                        </p>
                      )}
                    </Panel>
  
                    <Panel
                      title="Book snapshot estimate"
                      subtitle="Historical order-book depth"
                      icon={<Layers className="size-4" aria-hidden />}
                    >
                      <div className="rounded-card border border-dashed border-line bg-bg/35 px-4 py-5 text-center text-xs">
                        <p className="font-display font-semibold text-text2">
                          Historical order-book snapshots are not available in v1
                        </p>
                        <p className="mx-auto mt-1.5 max-w-xl text-[11px] leading-relaxed text-text3">
                          The world snapshot stores bounded candles, Global Tape prints, news articles
                          and your own orders, but not historical book depth per tick. Replay therefore
                          shows the price, tape, headline and own-order timeline only — no synthetic
                          depth is fabricated.
                          {activeSku && (
                            <>
                              {' '}
                              You can view the current live book on the{' '}
                              <Link
                                to={`/market/${encodeURIComponent(activeSku)}`}
                                className="text-lavender-dim hover:underline"
                              >
                                live market page
                              </Link>
                              .
                            </>
                          )}
                        </p>
                      </div>
                    </Panel>
    </>
  )
}
