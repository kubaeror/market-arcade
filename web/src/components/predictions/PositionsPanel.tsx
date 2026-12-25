import { useState } from 'react'
import { Link } from 'react-router-dom'
import { ArrowRight, Wallet } from 'lucide-react'

import { errorMessage, isApiError } from '../../api/client'
import type {
  PredictionPositionView,
  PredictionTradePreview,
  PredictionTradeRequest,
} from '../../api/types'
import { usePredictionPreviewTrade, usePredictionTrade } from '../../hooks/predictionsQueries'
import { cn } from '../../lib/cn'
import { formatSignedUsd, formatUsd, formatWorldTime } from '../../lib/format'
import {
  formatPredictionCents,
  formatSharesMicro,
  positionAvgPriceCents,
  predictionErrorGuidance,
  predictionOutcomeLabel,
  predictionPositionStatusLabel,
} from '../../lib/predictions'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Modal } from '../ui/Modal'
import { EmptyState } from '../ui/States'
import { Table, TBody, TD, TH, THead, TR } from '../ui/Table'
import { Usd } from '../ui/Usd'
import { useToast } from '../ui/ToastContext'

export function PositionsPanel({
  positions,
  worldNow,
}: {
  positions: PredictionPositionView[]
  worldNow: number
}) {
  const toast = useToast()
  const previewTrade = usePredictionPreviewTrade()
  const executeTrade = usePredictionTrade()
  const [closeTarget, setCloseTarget] = useState<PredictionPositionView | null>(null)
  const [preview, setPreview] = useState<PredictionTradePreview | null>(null)
  const [error, setError] = useState<unknown>(null)

  const requestFor = (position: PredictionPositionView): PredictionTradeRequest => ({
    market_id: position.market_id,
    side: position.side,
    action: 'sell',
    sell_all: true,
  })

  const startClose = (position: PredictionPositionView) => {
    if (previewTrade.isPending) {
      return
    }
    setCloseTarget(position)
    setPreview(null)
    setError(null)
    previewTrade.mutate(requestFor(position), {
      onSuccess: (data) => setPreview(data.preview),
      onError: (err) => setError(err),
    })
  }

  const closeModal = () => {
    setCloseTarget(null)
    setPreview(null)
    setError(null)
  }

  const confirmClose = () => {
    if (!closeTarget) {
      return
    }
    executeTrade.mutate(requestFor(closeTarget), {
      onSuccess: (data) => {
        const pnl = data.result.realized_pnl_cents
        toast.success(
          `Sold ${formatSharesMicro(data.result.preview.shares_micro)} ${closeTarget.side.toUpperCase()} shares for ${formatUsd(data.result.preview.net_credit_cents)}${pnl !== 0 ? ` · realized ${formatSignedUsd(pnl)}` : ''}.`,
          'Position closed',
        )
        closeModal()
      },
      onError: (err) => setError(err),
    })
  }

  if (positions.length === 0) {
    return (
      <EmptyState
        icon={<Wallet className="size-5" aria-hidden />}
        title="No prediction positions yet"
        description="Buy YES or NO shares on an open market. Your shares, cost basis and unrealized P&L will appear here until resolution."
        action={
          <Link to="/predictions">
            <Button variant="market" size="sm" rightIcon={<ArrowRight className="size-3.5" />}>
              Browse markets
            </Button>
          </Link>
        }
      />
    )
  }

  const active = positions.filter((position) => position.status === 'open')
  const past = positions.filter((position) => position.status !== 'open')
  const totalValue = positions.reduce((sum, position) => sum + position.value_cents, 0)
  const totalPnl = positions.reduce((sum, position) => sum + position.unrealized_pnl_cents, 0)

  return (
    <div className="space-y-3">
      <div className="grid gap-2.5 sm:grid-cols-3">
        <SummaryStat label="Open positions" value={String(active.length)} />
        <SummaryStat label="Mark-to-market value" value={formatUsd(totalValue)} />
        <SummaryStat
          label="Unrealized P&L (open)"
          value={formatSignedUsd(
            active.reduce((sum, position) => sum + position.unrealized_pnl_cents, 0),
          )}
          tone={active.reduce((sum, position) => sum + position.unrealized_pnl_cents, 0) >= 0 ? 'profit' : 'loss'}
        />
      </div>

      <section className="panel-surface overflow-hidden">
        <header className="flex items-center justify-between gap-2 border-b border-line px-4 py-3">
          <div>
            <h2 className="font-display text-sm font-semibold text-text">My positions</h2>
            <p className="text-[11px] text-text3">
              Shares stay in your position through close and settle automatically at resolution.
            </p>
          </div>
          <Badge tone="lavender-dim" mono>
            total mark {formatUsd(totalValue)}
          </Badge>
        </header>
        <div className="overflow-x-auto">
          <Table>
            <THead>
              <TR>
                <TH>Market</TH>
                <TH>Side</TH>
                <TH className="text-right">Shares</TH>
                <TH className="text-right">Avg price</TH>
                <TH className="text-right">Current</TH>
                <TH className="text-right">Value</TH>
                <TH className="text-right">P/L</TH>
                <TH>Status</TH>
                <TH />
              </TR>
            </THead>
            <TBody>
              {positions.map((position) => {
                const key = `${position.market_id}:${position.side}`
                const avg = positionAvgPriceCents(position.cost_basis_cents, position.shares_micro)
                const canClose = position.status === 'open' && position.close_at_ms > worldNow
                return (
                  <TR key={key}>
                    <TD className="max-w-[260px]">
                      <Link
                        to={`/predictions/${encodeURIComponent(position.market_id)}`}
                        className="line-clamp-2 font-medium text-text hover:text-lavender-dim"
                      >
                        {position.question}
                      </Link>
                      <p className="num mt-0.5 text-[10px] text-text3">
                        {position.market_id} · {position.category}
                      </p>
                    </TD>
                    <TD>
                      <Badge tone={position.side === 'yes' ? 'profit' : 'loss'}>
                        {position.side.toUpperCase()}
                      </Badge>
                    </TD>
                    <TD className="num text-right">{formatSharesMicro(position.shares_micro)}</TD>
                    <TD className="num text-right">
                      {avg != null ? formatPredictionCents(avg) : '—'}
                    </TD>
                    <TD className="num text-right">{formatPredictionCents(position.price_cents)}</TD>
                    <TD className="num text-right">
                      <Usd cents={position.value_cents} />
                    </TD>
                    <TD
                      className={cn(
                        'num text-right font-medium',
                        position.unrealized_pnl_cents >= 0 ? 'text-profit' : 'text-loss',
                      )}
                    >
                      {position.status === 'resolved' || position.status === 'void'
                        ? '—'
                        : formatSignedUsd(position.unrealized_pnl_cents)}
                    </TD>
                    <TD>
                      <div className="space-y-1">
                        <Badge
                          tone={
                            position.status === 'open'
                              ? 'lavender-dim'
                              : position.status === 'closed'
                                ? 'warn'
                                : 'neutral'
                          }
                        >
                          {predictionPositionStatusLabel(
                            position.status,
                            position.close_at_ms,
                            worldNow,
                          )}
                        </Badge>
                        {(position.status === 'resolved' || position.status === 'void') && (
                          <p className="text-[10px] text-text3">
                            {predictionOutcomeLabel(position.status, position.resolved_outcome)}
                          </p>
                        )}
                        {position.status === 'open' && (
                          <p className="num text-[10px] text-text3">
                            closes {formatWorldTime(position.close_at_ms)}
                          </p>
                        )}
                      </div>
                    </TD>
                    <TD className="text-right">
                      {canClose ? (
                        <Button
                          variant="secondary"
                          size="xs"
                          onClick={() => startClose(position)}
                          disabled={previewTrade.isPending}
                        >
                          Close
                        </Button>
                      ) : (
                        <Link
                          to={`/predictions/${encodeURIComponent(position.market_id)}`}
                          className="inline-flex items-center gap-1 text-[11px] text-lavender-dim hover:underline"
                        >
                          Details <ArrowRight className="size-3" aria-hidden />
                        </Link>
                      )}
                    </TD>
                  </TR>
                )
              })}
            </TBody>
          </Table>
        </div>
        {past.length > 0 && (
          <p className="border-t border-line px-4 py-2 text-[10px] text-text3">
            {past.length} settled position{past.length === 1 ? '' : 's'} shown above · all-time mark{' '}
            {formatUsd(totalValue)} · total P/L {formatSignedUsd(totalPnl)} (open + historical marks).
          </p>
        )}
      </section>

      <Modal
        open={Boolean(closeTarget)}
        onClose={closeModal}
        title="Close prediction position"
        description={
          closeTarget
            ? `Sell all ${formatSharesMicro(closeTarget.shares_micro)} ${closeTarget.side.toUpperCase()} shares of “${closeTarget.question}”.`
            : undefined
        }
        size="sm"
        footer={
          <>
            <Button variant="ghost" onClick={closeModal} disabled={executeTrade.isPending}>
              Cancel
            </Button>
            <Button
              variant="primary"
              onClick={confirmClose}
              disabled={!preview || executeTrade.isPending}
              loading={executeTrade.isPending}
            >
              Confirm sell
            </Button>
          </>
        }
      >
        {previewTrade.isPending ? (
          <p className="text-xs text-text2">Requesting sell preview…</p>
        ) : error ? (
          <div className="space-y-2 rounded-card border border-loss/30 bg-loss/8 p-3 text-xs text-loss">
            <p>{errorMessage(error)}</p>
            {isApiError(error) && (
              <p className="text-[11px] text-text2">
                {predictionErrorGuidance(error.code, error.details).guidance}
              </p>
            )}
          </div>
        ) : preview ? (
          <div className="space-y-2 text-xs">
            <DetailRow label="Shares sold" value={formatSharesMicro(preview.shares_micro)} />
            <DetailRow label="Average price" value={formatPredictionCents(preview.avg_price_cents)} />
            <DetailRow label="Fee" value={formatUsd(preview.fee_cents)} />
            <DetailRow label="Net credit to Vault Balance" value={formatUsd(preview.net_credit_cents)} />
            <DetailRow label="Vault Balance after" value={formatUsd(preview.balance_after_cents)} />
            <p className="text-[11px] leading-relaxed text-text3">
              Selling returns pool liquidity at the current price. The quote is revalidated when
              you confirm.
            </p>
          </div>
        ) : null}
      </Modal>
    </div>
  )
}

function SummaryStat({
  label,
  value,
  tone = 'default',
}: {
  label: string
  value: string
  tone?: 'default' | 'profit' | 'loss'
}) {
  return (
    <div className="rounded-card border border-line bg-surface px-3.5 py-2.5 shadow-card">
      <p className="text-[10px] tracking-wide text-text3 uppercase">{label}</p>
      <p
        className={cn(
          'num mt-0.5 text-sm font-semibold',
          tone === 'profit' ? 'text-profit' : tone === 'loss' ? 'text-loss' : 'text-text',
        )}
      >
        {value}
      </p>
    </div>
  )
}

function DetailRow({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex items-center justify-between gap-3 border-b border-line/60 pb-1.5">
      <span className="text-text3">{label}</span>
      <span className="num font-medium text-text">{value}</span>
    </div>
  )
}
