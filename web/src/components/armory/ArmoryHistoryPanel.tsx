import { useMemo } from 'react'
import { CheckCircle2, History, RefreshCw, Ticket } from 'lucide-react'

import { useArmoryHistory } from '../../hooks/progressionQueries'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { formatQty, formatWorldTime } from '../../lib/format'
import { instanceDisplayName, itemDisplayName, stackDisplayName } from '../../lib/skuDisplay'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Panel } from '../ui/Card'
import { SkeletonRows } from '../ui/Skeleton'
import { EmptyState, ErrorState } from '../ui/States'
import { Table, TBody, TD, TH, THead, TR } from '../ui/Table'

export function ArmoryHistoryPanel() {
  const historyQuery = useArmoryHistory()
  const history = historyQuery.data
  const skus = useMemo(
    () => (history?.redemptions ?? []).map((redemption) => redemption.sku),
    [history?.redemptions],
  )
  const lookup = useSkuLookup(skus)

  return (
    <Panel
      tone="lavender"
      icon={<History className="size-4" />}
      title="Armory history"
      subtitle="Lifetime credits, redemptions and rotation records"
      action={
        <Button
          variant="ghost"
          size="sm"
          leftIcon={<RefreshCw className="size-3.5" />}
          onClick={() => void historyQuery.refetch()}
          loading={historyQuery.isFetching}
          aria-label="Refresh Armory history"
        />
      }
    >
      {historyQuery.isLoading ? (
        <SkeletonRows rows={4} label="Loading Armory history…" />
      ) : historyQuery.isError ? (
        <ErrorState error={historyQuery.error} compact onRetry={() => void historyQuery.refetch()} />
      ) : !history ? (
        <p className="py-6 text-center text-xs text-text3">Armory history unavailable.</p>
      ) : (
        <div className="space-y-4">
          <div className="grid gap-2 sm:grid-cols-2 lg:grid-cols-4">
            <HistoryStat label="Credits wallet" value={formatQty(history.credits)} tone="lavender" />
            <HistoryStat label="Lifetime credits earned" value={formatQty(history.lifetime_credits_earned)} />
            <HistoryStat label="Lifetime credits spent" value={formatQty(history.lifetime_credits_spent)} />
            <HistoryStat label="Lifetime redemptions" value={formatQty(history.lifetime_redemptions)} />
          </div>

          {history.redemptions.length === 0 ? (
            <EmptyState
              icon={<Ticket className="size-5" />}
              title="No Armory redemptions yet"
              description="Redeem an offer with Armory Credits and it will appear here with credits spent, minted item, cost basis and Market-lock expiry."
              className="py-8"
            />
          ) : (
            <div className="overflow-hidden rounded-xl border border-line">
              <Table>
                <THead>
                  <TR>
                    <TH>World time</TH>
                    <TH>Offer / item</TH>
                    <TH className="text-right">Qty</TH>
                    <TH className="text-right">Credits</TH>
                    <TH>Minted</TH>
                    <TH>Market unlock</TH>
                  </TR>
                </THead>
                <TBody>
                  {history.redemptions.map((redemption) => {
                    const detail = lookup.get(redemption.sku)
                    return (
                      <TR key={redemption.id}>
                        <TD className="whitespace-nowrap text-[11px] text-text3">
                          {formatWorldTime(redemption.world_time_ms)}
                          <span className="block text-[10px] text-text3">rot #{redemption.rotation_index}</span>
                        </TD>
                        <TD>
                          <p
                            className="text-xs font-semibold text-text"
                            title={itemDisplayName({ name: detail?.name, sku: redemption.sku })}
                          >
                            {itemDisplayName({ name: detail?.name, sku: redemption.sku })}
                          </p>
                          <p className="num text-[10px] text-text3" title={redemption.offer_id}>
                            {redemption.offer_id.replace(/^arm_offer_?/, 'Offer #')}
                          </p>
                        </TD>
                        <TD className="num text-right text-text">×{formatQty(redemption.qty)}</TD>
                        <TD className="num text-right font-semibold text-lavender">
                          {formatQty(redemption.cost_credits)}
                        </TD>
                        <TD className="text-[11px] text-text2">
                          {redemption.instance_id ? (
                            <span className="num" title={`Instance ID: ${redemption.instance_id}`}>
                              {instanceDisplayName(redemption.instance_id)}
                            </span>
                          ) : redemption.stack_id ? (
                            <span className="num" title={`Stack ID: ${redemption.stack_id}`}>
                              {stackDisplayName(redemption.stack_id)}
                            </span>
                          ) : (
                            '—'
                          )}
                        </TD>
                        <TD className="whitespace-nowrap text-[11px] text-text3">
                          {formatWorldTime(redemption.unlock_at_ms)}
                        </TD>
                      </TR>
                    )
                  })}
                </TBody>
              </Table>
            </div>
          )}

          {history.rotations.length > 0 && (
            <section className="space-y-2">
              <h3 className="micro-label flex items-center gap-1.5 text-text3">
                <CheckCircle2 className="size-3.5 text-profit" aria-hidden /> Rotation history
              </h3>
              <div className="grid gap-2 sm:grid-cols-2 lg:grid-cols-4">
                {history.rotations.map((rotation) => (
                  <div
                    key={`${rotation.rotation_index}-${rotation.observed_at_ms}`}
                    className="rounded-xl border border-line bg-bg/40 px-3 py-2 text-[11px]"
                  >
                    <p className="flex items-center justify-between gap-2 font-semibold text-text">
                      Rotation #{rotation.rotation_index}
                      <Badge tone="outline" className="text-micro">
                        4-week cycle
                      </Badge>
                    </p>
                    <p className="mt-1 text-[10px] text-text3">
                      Observed {formatWorldTime(rotation.observed_at_ms)}
                    </p>
                    <p className="text-[10px] text-text3">Ended {formatWorldTime(rotation.ends_at_ms)}</p>
                  </div>
                ))}
              </div>
            </section>
          )}
        </div>
      )}
    </Panel>
  )
}

function HistoryStat({
  label,
  value,
  tone = 'default',
}: {
  label: string
  value: string
  tone?: 'default' | 'lavender'
}) {
  return (
    <div className="rounded-xl border border-line bg-bg/40 px-3 py-2">
      <p className="text-[10px] tracking-wide text-text3 uppercase">{label}</p>
      <p className={`num mt-1 font-display text-lg font-bold ${tone === 'lavender' ? 'text-lavender' : 'text-text'}`}>
        {value}
      </p>
    </div>
  )
}
