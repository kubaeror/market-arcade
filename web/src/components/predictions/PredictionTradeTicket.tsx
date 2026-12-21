import { useMemo, useState } from 'react'
import { CheckCircle2, Info, Lock, TrendingDown, TrendingUp } from 'lucide-react'

import { isApiError } from '../../api/client'
import type {
  PredictionDetailResponse,
  PredictionPositionView,
  PredictionSide,
  PredictionTradePreview,
  PredictionTradeRequest,
} from '../../api/types'
import { usePredictionPreviewTrade, usePredictionTrade } from '../../hooks/predictionsQueries'
import { cn } from '../../lib/cn'
import { formatSignedUsd, formatUsd, parseUsdToCents } from '../../lib/format'
import {
  formatPredictionCents,
  formatPredictionPercent,
  formatSharesMicro,
  parseSharesInput,
  predictionBuyPayoff,
  predictionErrorGuidance,
  predictionOutcomeLabel,
  predictionSellProceeds,
} from '../../lib/predictions'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { InlineError } from '../ui/States'
import { useToast } from '../ui/ToastContext'

export function PredictionTradeTicket({
  detail,
  positions,
  vaultBalanceCents,
  worldNow,
}: {
  detail: PredictionDetailResponse
  positions: PredictionPositionView[]
  vaultBalanceCents: number
  worldNow: number
}) {
  const market = detail.market
  const toast = useToast()
  const previewTrade = usePredictionPreviewTrade()
  const executeTrade = usePredictionTrade()
  const [side, setSide] = useState<PredictionSide>('yes')
  const [action, setAction] = useState<'buy' | 'sell'>('buy')
  const [amountInput, setAmountInput] = useState('')
  const [sharesInput, setSharesInput] = useState('')
  const [sellAll, setSellAll] = useState(false)
  const [preview, setPreview] = useState<PredictionTradePreview | null>(null)
  const [error, setError] = useState<unknown>(null)
  const [lastRealized, setLastRealized] = useState<number | null>(null)

  const heldShares = useMemo(() => {
    return positions
      .filter((position) => position.market_id === detail.market_id && position.side === side)
      .reduce((sum, position) => sum + position.shares_micro, 0)
  }, [positions, detail.market_id, side])

  const tradable = detail.status === 'open' && detail.close_at_ms > worldNow
  const priceYes = detail.price_yes_cents
  const priceNo = detail.price_no_cents

  const resetPreview = () => {
    setPreview(null)
    setError(null)
  }

  const buildBody = (): PredictionTradeRequest | null => {
    if (action === 'buy') {
      const amount = parseUsdToCents(amountInput)
      if (amount == null) {
        return null
      }
      return { market_id: detail.market_id, side, action: 'buy', amount_cents: amount }
    }
    if (sellAll) {
      return { market_id: detail.market_id, side, action: 'sell', sell_all: true }
    }
    const shares = parseSharesInput(sharesInput)
    if (shares == null) {
      return null
    }
    return { market_id: detail.market_id, side, action: 'sell', shares_micro: shares }
  }

  const body = buildBody()
  const canPreview = tradable && body != null && (action === 'buy' || heldShares > 0)

  const requestPreview = () => {
    if (!body || previewTrade.isPending) {
      return
    }
    setError(null)
    setLastRealized(null)
    previewTrade.mutate(body, {
      onSuccess: (data) => setPreview(data.preview),
      onError: (err) => {
        setPreview(null)
        setError(err)
      },
    })
  }

  const confirm = () => {
    if (!body || !preview || executeTrade.isPending) {
      return
    }
    setError(null)
    executeTrade.mutate(body, {
      onSuccess: (data) => {
        const result = data.result
        setLastRealized(result.realized_pnl_cents)
        toast.success(
          `${result.preview.side.toUpperCase()} ${result.preview.action} executed · ${formatSharesMicro(result.preview.shares_micro)} shares · Vault Balance ${formatUsd(result.balance_cents)}${result.realized_pnl_cents !== 0 ? ` · realized ${formatSignedUsd(result.realized_pnl_cents)}` : ''}.`,
          'Prediction trade filled',
        )
        setPreview(null)
        setAmountInput('')
        setSharesInput('')
        setSellAll(false)
      },
      onError: (err) => setError(err),
    })
  }

  if (!tradable) {
    return (
      <section className="panel-surface space-y-3 p-4">
        <div className="flex items-center gap-2">
          <span className="flex size-8 items-center justify-center rounded-[9px] border border-line bg-raised text-text3">
            <Lock className="size-4" aria-hidden />
          </span>
          <div>
            <h2 className="font-display text-sm font-semibold text-text">Trading closed</h2>
            <p className="text-[11px] text-text3">
              {detail.status === 'closed'
                ? 'This market is awaiting deterministic resolution.'
                : 'This market has settled.'}
            </p>
          </div>
        </div>
        <div className="rounded-card border border-line bg-bg/45 p-3 text-xs leading-relaxed text-text2">
          <p className="font-medium text-text">
            {predictionOutcomeLabel(detail.status, market.resolved_outcome)}
          </p>
          {market.resolution_detail && (
            <p className="mt-1 text-text3">{market.resolution_detail}</p>
          )}
          {market.resolved_at_ms != null && (
            <p className="num mt-1 text-[11px] text-text3">
              Resolved at world time {market.resolved_at_ms} · total payout{' '}
              {formatUsd(market.total_payout_cents)}
            </p>
          )}
        </div>
        <p className="text-[11px] leading-relaxed text-text3">
          Winning shares pay 100¢ each, losing shares 0¢. Void markets pay 50¢ per share. Payouts
          credit Vault Balance automatically.
        </p>
      </section>
    )
  }

  const sidePrice = side === 'yes' ? priceYes : priceNo
  const otherPrice = side === 'yes' ? priceNo : priceYes
  const errorGuidance = isApiError(error) ? predictionErrorGuidance(error.code, error.details) : null

  return (
    <section className="panel-surface overflow-hidden">
      <header className="flex items-center justify-between gap-2 border-b border-line px-4 py-3">
        <div>
          <h2 className="font-display text-sm font-semibold text-text">Trade ticket</h2>
          <p className="text-[11px] text-text3">Settles in Vault Balance</p>
        </div>
        <Badge tone="gold" mono>
          Vault {formatUsd(vaultBalanceCents)}
        </Badge>
      </header>
      <div className="space-y-4 p-4">
        <div className="grid grid-cols-2 gap-2" role="group" aria-label="Outcome side">
          {(['yes', 'no'] as PredictionSide[]).map((option) => {
            const optionPrice = option === 'yes' ? priceYes : priceNo
            const selected = side === option
            return (
              <button
                key={option}
                type="button"
                aria-pressed={selected}
                onClick={() => {
                  setSide(option)
                  setAction('buy')
                  resetPreview()
                }}
                className={cn(
                  'rounded-card border px-3 py-2.5 text-left transition-colors',
                  selected
                    ? option === 'yes'
                      ? 'border-profit/50 bg-profit/10'
                      : 'border-loss/50 bg-loss/10'
                    : 'border-line bg-bg/40 hover:border-line-strong',
                )}
              >
                <span
                  className={cn(
                    'text-[10px] font-semibold tracking-wide uppercase',
                    option === 'yes' ? 'text-profit' : 'text-loss',
                  )}
                >
                  {option === 'yes' ? 'Buy YES' : 'Buy NO'}
                </span>
                <p className="num mt-0.5 font-display text-lg font-bold text-text">
                  {formatPredictionPercent(optionPrice)}
                </p>
                <p className="num text-[10px] text-text3">{formatPredictionCents(optionPrice)} / share</p>
              </button>
            )
          })}
        </div>

        <div className="flex items-center justify-between gap-2">
          <div className="inline-flex rounded-control border border-line bg-bg/50 p-0.5" role="group" aria-label="Trade action">
            {(['buy', 'sell'] as const).map((option) => (
              <button
                key={option}
                type="button"
                aria-pressed={action === option}
                onClick={() => {
                  setAction(option)
                  resetPreview()
                }}
                disabled={option === 'sell' && heldShares === 0}
                className={cn(
                  'h-7 rounded-[8px] px-3 font-display text-[11px] font-semibold capitalize transition-colors disabled:opacity-40',
                  action === option ? 'bg-raised2 text-text' : 'text-text3 hover:text-text2',
                )}
              >
                {option}
              </button>
            ))}
          </div>
          <p className="num text-[11px] text-text3">
            You hold {formatSharesMicro(heldShares)} {side.toUpperCase()}
          </p>
        </div>

        {action === 'buy' ? (
          <label className="block">
            <span className="mb-1.5 flex items-center justify-between text-xs font-medium text-text2">
              <span>Amount to spend (USD)</span>
              <span className="text-[10px] text-text3">fee added on top</span>
            </span>
            <div className="flex items-center rounded-control border border-line bg-bg/70 focus-within:border-cyan/50">
              <span className="num pl-3 text-sm text-text3">$</span>
              <input
                type="text"
                inputMode="decimal"
                value={amountInput}
                onChange={(event) => {
                  setAmountInput(event.target.value)
                  resetPreview()
                }}
                placeholder="10.00"
                className="num h-10 w-full bg-transparent px-2 text-sm text-text outline-none placeholder:text-text3"
              />
            </div>
            <span className="mt-1 block text-[10px] text-text3">
              Estimated shares at {formatPredictionPercent(sidePrice)} ({formatPredictionCents(sidePrice)} each).
              Amount at risk = stake + fee; you cannot lose more than you pay.
            </span>
          </label>
        ) : (
          <div className="space-y-2">
            <label className="flex items-center gap-2 text-xs text-text2">
              <input
                type="checkbox"
                checked={sellAll}
                onChange={(event) => {
                  setSellAll(event.target.checked)
                  resetPreview()
                }}
                className="size-4 accent-cyan"
              />
              Sell all {formatSharesMicro(heldShares)} {side.toUpperCase()} shares
            </label>
            {!sellAll && (
              <label className="block">
                <span className="mb-1.5 block text-xs font-medium text-text2">Shares to sell</span>
                <div className="flex items-center rounded-control border border-line bg-bg/70 focus-within:border-cyan/50">
                  <input
                    type="text"
                    inputMode="decimal"
                    value={sharesInput}
                    onChange={(event) => {
                      setSharesInput(event.target.value)
                      resetPreview()
                    }}
                    placeholder="0.00"
                    className="num h-10 w-full bg-transparent px-3 text-sm text-text outline-none placeholder:text-text3"
                  />
                  <span className="pr-3 text-[11px] text-text3">shares</span>
                </div>
              </label>
            )}
          </div>
        )}

        <div className="grid grid-cols-2 gap-2 text-[11px]">
          <div className="rounded-lg border border-line bg-bg/40 px-2.5 py-2">
            <p className="text-[9px] tracking-wide text-text3 uppercase">Price</p>
            <p className="num mt-0.5 font-semibold text-text">
              {formatPredictionCents(sidePrice)} · {formatPredictionPercent(sidePrice)}
            </p>
          </div>
          <div className="rounded-lg border border-line bg-bg/40 px-2.5 py-2">
            <p className="text-[9px] tracking-wide text-text3 uppercase">
              {side === 'yes' ? 'NO' : 'YES'} counterpart
            </p>
            <p className="num mt-0.5 font-semibold text-text">
              {formatPredictionCents(otherPrice)} · {formatPredictionPercent(otherPrice)}
            </p>
          </div>
        </div>

        {error != null && (
          <div className="space-y-1.5">
            <InlineError
              error={
                errorGuidance
                  ? new Error(`${errorGuidance.title}: ${errorGuidance.guidance}`)
                  : error
              }
              onRetry={canPreview ? requestPreview : undefined}
            />
            {errorGuidance && (
              <p className="text-[11px] leading-relaxed text-warn">{errorGuidance.guidance}</p>
            )}
          </div>
        )}

        {preview && (
          <div className="rounded-card border border-cyan/25 bg-cyan/[0.04] p-3 text-xs">
            <p className="mb-2 flex items-center gap-1.5 font-display text-[11px] font-semibold tracking-wide text-cyan uppercase">
              <Info className="size-3.5" aria-hidden /> Preview
            </p>
            <dl className="space-y-1.5">
              <Row label="Shares" value={formatSharesMicro(preview.shares_micro)} />
              <Row label="Average price" value={`${formatPredictionCents(preview.avg_price_cents)} / share`} />
              <Row label="Fee" value={formatUsd(preview.fee_cents)} />
              {preview.action === 'buy' ? (
                <>
                  <Row label="Total debit (stake + fee)" value={formatUsd(preview.total_debit_cents)} />
                  <Row label="Max payout" value={formatUsd(preview.max_payout_cents)} />
                </>
              ) : (
                <>
                  <Row label="Net credit" value={formatUsd(preview.net_credit_cents)} />
                  <Row label="Realized P/L" value="Shown after fill" />
                </>
              )}
              <Row
                label="YES price after"
                value={`${formatPredictionCents(preview.new_price_yes_cents)} · ${formatPredictionPercent(preview.new_price_yes_cents)}`}
              />
              <Row label="Vault Balance after" value={formatUsd(preview.balance_after_cents)} />
              <Row label="Per-market position cap" value={formatUsd(preview.cap_cents)} />
            </dl>
            {preview.action === 'buy' ? (
              <BuyScenarios preview={preview} side={side} />
            ) : (
              <p className="mt-2 rounded-lg border border-line bg-bg/45 px-2.5 py-2 text-[11px] text-text2">
                Selling returns <span className="num font-semibold text-profit">{formatUsd(predictionSellProceeds(preview))}</span>{' '}
                to Vault Balance. No leverage is involved; you can only sell shares you own.
              </p>
            )}
          </div>
        )}

        {lastRealized != null && !preview && (
          <p className="flex items-center gap-1.5 text-[11px] text-profit">
            <CheckCircle2 className="size-3.5" aria-hidden /> Last fill realized{' '}
            {formatSignedUsd(lastRealized)}.
          </p>
        )}

        <div className="space-y-2">
          <Button
            variant={action === 'buy' ? 'primary' : 'market'}
            fullWidth
            onClick={preview ? confirm : requestPreview}
            loading={previewTrade.isPending || executeTrade.isPending}
            disabled={preview ? false : !canPreview}
            leftIcon={
              action === 'buy' ? (
                <TrendingUp className="size-4" aria-hidden />
              ) : (
                <TrendingDown className="size-4" aria-hidden />
              )
            }
          >
            {preview
              ? `Confirm ${action} ${side.toUpperCase()} · ${
                  action === 'buy'
                    ? formatUsd(preview.total_debit_cents)
                    : formatUsd(preview.net_credit_cents)
                }`
              : `Preview ${action} ${side.toUpperCase()}`}
          </Button>
          {preview && (
            <Button variant="ghost" size="sm" fullWidth onClick={resetPreview}>
              Edit order
            </Button>
          )}
          <p className="text-center text-[10px] leading-relaxed text-text3">
            No shorting · no leverage · max loss on a buy is stake + fee · winning shares pay 100¢,
            void pays 50¢.
          </p>
        </div>
      </div>
    </section>
  )
}

function Row({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex items-center justify-between gap-3">
      <dt className="text-text3">{label}</dt>
      <dd className="num font-medium text-text">{value}</dd>
    </div>
  )
}

function BuyScenarios({
  preview,
  side,
}: {
  preview: PredictionTradePreview
  side: PredictionSide
}) {
  const payoff = predictionBuyPayoff(preview)
  return (
    <div className="mt-2 grid gap-1.5 sm:grid-cols-2">
      <div className="rounded-lg border border-profit/25 bg-profit/8 px-2.5 py-2 text-[11px]">
        <p className="font-semibold text-profit">If {side.toUpperCase()} wins</p>
        <p className="num mt-0.5 text-text">
          Payout {formatUsd(payoff.maxPayoutCents)} · profit {formatSignedUsd(payoff.profitIfWinCents)}
        </p>
      </div>
      <div className="rounded-lg border border-loss/25 bg-loss/8 px-2.5 py-2 text-[11px]">
        <p className="font-semibold text-loss">If {side.toUpperCase()} loses</p>
        <p className="num mt-0.5 text-text">
          Amount at risk {formatSignedUsd(payoff.lossIfLoseCents)}
        </p>
      </div>
    </div>
  )
}
