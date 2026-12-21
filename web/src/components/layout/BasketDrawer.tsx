import { useEffect, useState } from 'react'
import { Link } from 'react-router-dom'
import {
  AlertTriangle,
  CheckCircle2,
  ListChecks,
  Play,
  ShieldAlert,
  ShoppingBasket,
  Trash2,
  XCircle,
} from 'lucide-react'
import { useMutation, useQueryClient } from '@tanstack/react-query'

import { errorMessage, isApiError } from '../../api/client'
import { marketApi } from '../../api/endpoints'
import { queryKeys } from '../../api/queryKeys'
import type { BasketExecuteResponse, BasketLeg, BasketPreviewResponse, BasketRequest } from '../../api/types'
import { useBasket } from '../../context/BasketContext'
import { cleanBasketLeg, describeBasketLeg } from '../../lib/basket'
import { cn } from '../../lib/cn'
import { formatSignedUsd, formatUsd } from '../../lib/format'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { Drawer } from '../ui/Drawer'
import { IconButton } from '../ui/IconButton'
import { ItemImage } from '../ui/ItemImage'
import { InlineError, EmptyState } from '../ui/States'
import { useToast } from '../ui/ToastContext'

export function BasketDrawer({ open, onClose }: { open: boolean; onClose: () => void }) {
  const basket = useBasket()
  const [stopOnFailure, setStopOnFailure] = useState(false)
  const [confirmOpen, setConfirmOpen] = useState(false)
  const [previewResult, setPreviewResult] = useState<BasketPreviewResponse | null>(null)
  const [previewFor, setPreviewFor] = useState<string | null>(null)
  const [executeResult, setExecuteResult] = useState<BasketExecuteResponse | null>(null)
  const [resultMeta, setResultMeta] = useState<Array<{ name: string; description: string }>>([])
  const queryClient = useQueryClient()
  const toast = useToast()

  useEffect(() => {
    if (!open) {
      setPreviewResult(null)
      setPreviewFor(null)
      setExecuteResult(null)
      setResultMeta([])
      setConfirmOpen(false)
    }
  }, [open])

  const buildRequest = (): BasketRequest => ({
    stop_on_failure: stopOnFailure,
    legs: basket.items.map((item): BasketLeg => cleanBasketLeg(item.leg)),
  })
  const requestSignature = JSON.stringify(buildRequest())
  // A preview only describes the exact current legs + Stop-on-failure setting.
  const activePreview = previewFor === requestSignature ? previewResult : null

  const refresh = () => {
    void queryClient.invalidateQueries({ queryKey: queryKeys.market.myOrdersPrefix })
    void queryClient.invalidateQueries({ queryKey: ['market', 'items'] })
    void queryClient.invalidateQueries({ queryKey: ['market', 'book'] })
    void queryClient.invalidateQueries({ queryKey: ['market', 'detail'] })
    void queryClient.invalidateQueries({ queryKey: queryKeys.me })
    void queryClient.invalidateQueries({ queryKey: queryKeys.status })
  }

  const preview = useMutation({
    mutationFn: (variables: { signature: string; request: BasketRequest }) =>
      marketApi.previewBasket(variables.request),
    onSuccess: (data, variables) => {
      setPreviewResult(data)
      setPreviewFor(variables.signature)
      setExecuteResult(null)
      if (data.all_ok) {
        toast.success(`All ${data.legs.length} leg(s) would execute.`, 'Basket preview ready')
      } else {
        toast.warning(
          `${data.failure_count} leg(s) would fail or be skipped.`,
          'Basket preview has issues',
        )
      }
    },
    onError: (error) => {
      setPreviewResult(null)
      setPreviewFor(null)
      toast.error(isApiError(error) ? `${error.code}: ${error.message}` : errorMessage(error), 'Preview failed')
    },
  })

  const previewNow = () =>
    preview.mutate({ signature: requestSignature, request: buildRequest() })

  const execute = useMutation({
    mutationFn: () => marketApi.executeBasket(buildRequest()),
    onSuccess: (data) => {
      setResultMeta(
        basket.items.map((item) => ({
          name: item.name,
          description: describeBasketLeg(item.leg),
        })),
      )
      setExecuteResult(data)
      setPreviewResult(null)
      setConfirmOpen(false)
      if (data.failed === 0) {
        toast.success(
          `${data.executed} leg(s) executed${data.skipped > 0 ? `, ${data.skipped} skipped` : ''}.`,
          'Basket executed',
        )
      } else {
        toast.warning(
          `${data.executed} executed · ${data.failed} failed · ${data.skipped} skipped`,
          'Basket finished with issues',
        )
      }
      // Remove executed legs from the basket so a retry never duplicates a fill.
      data.legs.forEach((leg, index) => {
        if (leg.status === 'executed' && basket.items[index]) {
          basket.removeItem(basket.items[index].id)
        }
      })
      refresh()
    },
    onError: (error) => {
      setConfirmOpen(false)
      toast.error(
        isApiError(error) ? `${error.code}: ${error.message}` : errorMessage(error),
        'Basket execution failed',
      )
    },
  })

  const pending = preview.isPending || execute.isPending

  return (
    <>
      <Drawer
        open={open}
        onClose={onClose}
        width="md"
        title={
          <span className="flex items-center gap-2">
            <ShoppingBasket className="size-4 text-lavender-dim" aria-hidden /> Basket
            <span className="num text-xs text-text3">({basket.count}/10 legs)</span>
          </span>
        }
        subtitle="Sequential legs — preview first, execute per leg. Not atomic across SKUs."
        footer={
          <div className="space-y-2.5">
            <label className="flex cursor-pointer items-start gap-2.5 text-xs">
              <input
                type="checkbox"
                checked={stopOnFailure}
                onChange={(event) => setStopOnFailure(event.target.checked)}
                className="mt-0.5 size-4 accent-warn"
              />
              <span>
                <span className="font-medium text-text">Stop on failure</span>
                <span className="block text-[10px] text-text3">
                  Skip remaining legs after the first failed leg
                </span>
              </span>
            </label>
            <div className="flex gap-2">
              <Button
                variant="secondary"
                fullWidth
                loading={preview.isPending}
                disabled={basket.count === 0 || pending}
                onClick={previewNow}
                leftIcon={<ListChecks className="size-4" />}
              >
                Preview
              </Button>
              <Button
                variant="market"
                fullWidth
                loading={execute.isPending}
                disabled={basket.count === 0 || pending}
                onClick={() => setConfirmOpen(true)}
                leftIcon={<Play className="size-4" />}
              >
                Execute basket
              </Button>
            </div>
          </div>
        }
      >
        {preview.isError && (
          <div className="mb-3">
            <InlineError error={preview.error} onRetry={previewNow} />
          </div>
        )}

        {basket.items.length === 0 && !executeResult ? (
          <EmptyState
            icon={<ShoppingBasket className="size-5" />}
            title="Your basket is empty"
            description="Add limit or market legs from any Market card or item ticket. Legs run strictly in order and can stop on first failure."
            action={
              <Link to="/market" onClick={onClose} className="text-xs font-semibold text-lavender-dim hover:underline">
                Browse the Market
              </Link>
            }
          />
        ) : (
          <div className="space-y-3">
            {basket.items.length > 0 && (
              <div className="flex items-center justify-between">
                <span className="micro-label text-text3">Legs (in order)</span>
                <button
                  type="button"
                  onClick={() => {
                    basket.clear()
                    setPreviewResult(null)
                  }}
                  disabled={pending}
                  className="inline-flex items-center gap-1 text-[11px] text-text3 hover:text-loss disabled:opacity-40"
                >
                  <Trash2 className="size-3" aria-hidden /> Clear all
                </button>
              </div>
            )}

            {basket.items.map((item, index) => {
              const legPreview = activePreview?.legs.find((leg) => leg.index === index)
              const legResult = executeResult?.legs.find((leg) => leg.index === index)
              return (
                <div
                  key={item.id}
                  className={cn(
                    'rounded-card border p-2.5 transition-colors',
                    legResult
                      ? legResult.status === 'executed'
                        ? 'border-profit/30 bg-profit/[0.04]'
                        : legResult.status === 'skipped'
                          ? 'border-line bg-surface/40 opacity-70'
                          : 'border-loss/35 bg-loss/[0.05]'
                      : 'border-line bg-bg/40',
                  )}
                >
                  <div className="flex items-start gap-2.5">
                    <span className="num flex size-6 shrink-0 items-center justify-center rounded-md border border-line bg-raised text-[10px] text-text3">
                      {index + 1}
                    </span>
                    <div className="size-12 shrink-0 overflow-hidden rounded-lg border border-line bg-bg">
                      <ItemImage
                        image={item.image}
                        alt={item.name}
                        className="size-full p-1"
                        glowColor={item.rarityColor}
                      />
                    </div>
                    <div className="min-w-0 flex-1">
                      <div className="flex items-start justify-between gap-2">
                        <Link
                          to={`/market/${encodeURIComponent(item.sku)}`}
                          onClick={onClose}
                          className="line-clamp-1 text-xs font-semibold text-text hover:text-lavender-dim"
                        >
                          {item.name}
                        </Link>
                        {!legResult && (
                          <IconButton
                            label={`Remove leg ${index + 1} from basket`}
                            size="sm"
                            tone="ghost"
                            disabled={pending}
                            onClick={() => {
                              basket.removeItem(item.id)
                              setPreviewResult(null)
                            }}
                          >
                            <Trash2 className="size-3.5" />
                          </IconButton>
                        )}
                      </div>
                      <p className="num mt-0.5 text-[11px] text-lavender-dim">{describeBasketLeg(item.leg)}</p>
                      <p className="num mt-0.5 truncate text-[10px] text-text3">{item.sku}</p>
                      {legPreview && (
                        <div className="mt-1.5 flex flex-wrap items-center gap-1.5 text-[10px]">
                          {legPreview.skipped ? (
                            <Badge tone="neutral">Skipped</Badge>
                          ) : legPreview.ok ? (
                            <Badge tone="profit">
                              <CheckCircle2 className="size-3" aria-hidden /> OK
                            </Badge>
                          ) : (
                            <Badge tone="loss">
                              <XCircle className="size-3" aria-hidden /> Fails
                            </Badge>
                          )}
                          {legPreview.order_preview && (
                            <span className="num text-text2">
                              {legPreview.order_preview.side === 'buy'
                                ? `cost ${formatUsd(legPreview.order_preview.escrow_required_cents)}`
                                : `net ${formatUsd(legPreview.order_preview.net_proceeds_cents)}`}
                              {legPreview.order_preview.fee_cents > 0 &&
                                ` · fee ${formatUsd(legPreview.order_preview.fee_cents)}`}
                            </span>
                          )}
                          {legPreview.ladder_preview && (
                            <span className="num text-text2">
                              {legPreview.ladder_preview.side === 'buy'
                                ? `escrow ${formatUsd(legPreview.ladder_preview.total_escrow_required_cents)}`
                                : `gross ${formatUsd(legPreview.ladder_preview.total_gross_cents)}`}
                            </span>
                          )}
                          {legPreview.error && (
                            <span className="text-loss">
                              {legPreview.error.code}: {legPreview.error.message}
                            </span>
                          )}
                        </div>
                      )}
                      {legResult && (
                        <div className="mt-1.5 flex flex-wrap items-center gap-1.5 text-[10px]">
                          <Badge
                            tone={
                              legResult.status === 'executed'
                                ? 'profit'
                                : legResult.status === 'skipped'
                                  ? 'neutral'
                                  : 'loss'
                            }
                          >
                            {legResult.status}
                          </Badge>
                          {legResult.trades.length > 0 && (
                            <span className="num text-text2">
                              {legResult.trades.length} fill(s) ·{' '}
                              {formatUsd(
                                legResult.trades.reduce((sum, trade) => sum + trade.gross_cents, 0),
                              )}{' '}
                              gross
                            </span>
                          )}
                          {legResult.error && (
                            <span className="text-loss">
                              {legResult.error.code}: {legResult.error.message}
                            </span>
                          )}
                        </div>
                      )}
                    </div>
                  </div>
                </div>
              )
            })}

            {activePreview && (
              <div className="rounded-card border border-purple/25 bg-purple/[0.04] p-3 text-xs">
                <p className="micro-label mb-2 flex items-center gap-1.5 text-lavender-dim">
                  <ListChecks className="size-3.5" aria-hidden /> Sequential preview
                </p>
                <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
                  <Metric label="Est. cost" value={formatUsd(activePreview.total_estimated_cost_cents)} />
                  <Metric label="Est. proceeds" value={formatUsd(activePreview.total_estimated_proceeds_cents)} />
                  <Metric label="Fees" value={formatUsd(activePreview.total_fees_cents)} />
                  <Metric
                    label="Failures"
                    value={String(activePreview.failure_count)}
                    tone={activePreview.failure_count > 0 ? 'loss' : 'profit'}
                  />
                </div>
                {!activePreview.all_ok && (
                  <p className="mt-2 flex items-start gap-1.5 text-[11px] text-warn">
                    <AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
                    Preview is sequential: later legs see the cash, inventory and book left by earlier
                    simulated legs. Fix failed legs before executing.
                  </p>
                )}
              </div>
            )}

            {executeResult && (
              <div className="rounded-card border border-profit/25 bg-profit/[0.04] p-3 text-xs">
                <p className="micro-label mb-2 flex items-center gap-1.5 text-profit">
                  <CheckCircle2 className="size-3.5" aria-hidden /> Execution result
                </p>
                <div className="flex flex-wrap items-center gap-2">
                  <Badge tone="profit">{executeResult.executed} executed</Badge>
                  <Badge tone={executeResult.failed > 0 ? 'loss' : 'neutral'}>
                    {executeResult.failed} failed
                  </Badge>
                  <Badge tone={executeResult.skipped > 0 ? 'warn' : 'neutral'}>
                    {executeResult.skipped} skipped
                  </Badge>
                  <span className="num text-[10px] text-text3">rev {executeResult.revision}</span>
                </div>
                {executeResult.legs.some((leg) => leg.trades.length > 0) && (
                  <p className="num mt-2 text-[11px] text-text2">
                    Total filled gross:{' '}
                    {formatSignedUsd(
                      executeResult.legs.reduce(
                        (sum, leg) => sum + leg.trades.reduce((acc, trade) => acc + trade.gross_cents, 0),
                        0,
                      ),
                    )}
                  </p>
                )}
                <ul className="mt-2.5 space-y-1 border-t border-profit/15 pt-2">
                  {executeResult.legs.map((leg) => {
                    const meta = resultMeta[leg.index]
                    return (
                      <li key={leg.index} className="flex flex-wrap items-center gap-2 text-[11px]">
                        <span className="num text-text3">{leg.index + 1}.</span>
                        <span className="min-w-0 flex-1 truncate text-text">
                          {meta?.name ?? leg.sku ?? leg.kind}
                        </span>
                        <span className="num hidden text-[10px] text-lavender-dim sm:inline">
                          {meta?.description ?? leg.kind}
                        </span>
                        <Badge
                          tone={
                            leg.status === 'executed'
                              ? 'profit'
                              : leg.status === 'skipped'
                                ? 'neutral'
                                : 'loss'
                          }
                        >
                          {leg.status}
                        </Badge>
                        {leg.error && (
                          <span className="w-full text-[10px] text-loss">
                            {leg.error.code}: {leg.error.message}
                          </span>
                        )}
                      </li>
                    )
                  })}
                </ul>
              </div>
            )}
          </div>
        )}
      </Drawer>

      <ConfirmDialog
        open={confirmOpen}
        onClose={() => setConfirmOpen(false)}
        onConfirm={() => execute.mutate()}
        title="Execute basket?"
        description={`${basket.count} leg(s) will run sequentially in order. This is not atomic across SKUs — each leg is its own command.`}
        confirmLabel={`Execute ${basket.count} leg(s)`}
        variant="market"
        loading={execute.isPending}
      >
        <div className="space-y-2 text-xs text-text2">
          <p className="flex items-start gap-2 rounded-lg border border-warn/25 bg-warn/8 p-2.5 text-warn">
            <ShieldAlert className="mt-0.5 size-4 shrink-0" aria-hidden />
            Filled trades are final. If a leg fails, remaining legs still run unless “Stop on failure”
            is enabled.
          </p>
          <ul className="max-h-40 space-y-1 overflow-y-auto">
            {basket.items.map((item, index) => (
              <li key={item.id} className="num flex gap-2 text-[11px]">
                <span className="text-text3">{index + 1}.</span>
                <span className="truncate text-text">{item.name}</span>
                <span className="ml-auto shrink-0 text-lavender-dim">{describeBasketLeg(item.leg)}</span>
              </li>
            ))}
          </ul>
          <p className="text-[11px] text-text3">
            Stop on failure: <span className="text-text2">{stopOnFailure ? 'enabled' : 'disabled'}</span>
          </p>
        </div>
      </ConfirmDialog>
    </>
  )
}

function Metric({
  label,
  value,
  tone = 'default',
}: {
  label: string
  value: string
  tone?: 'default' | 'profit' | 'loss'
}) {
  return (
    <div>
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
