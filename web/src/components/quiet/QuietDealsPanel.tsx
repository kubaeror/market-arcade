import { useMemo, useState } from 'react'
import { useMutation, useQueryClient } from '@tanstack/react-query'
import { Clock3, EyeOff, HandCoins, Inbox } from 'lucide-react'

import { errorMessage } from '../../api/client'
import { quietApi } from '../../api/endpoints'
import type { MarketItemSummary, QuietDeal } from '../../api/types'
import { shortRef } from '../../lib/actorLabels'
import { cn } from '../../lib/cn'
import { formatCountdown, formatSignedUsd, formatUsd, pluralize } from '../../lib/format'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { invalidateVenues } from '../../lib/invalidation'
import {
  quietArchetypeLabel,
  quietDealCanAccept,
  quietDealNeedsAnswer,
  quietDealStatusLabel,
  quietDealStatusTone,
  quietInstanceLineLabels,
  quietPctLabel,
} from '../../lib/quiet'
import { itemDisplayName } from '../../lib/skuDisplay'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Card } from '../ui/Card'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { SkeletonRows } from '../ui/Skeleton'
import { EmptyState, ErrorState, InlineError } from '../ui/States'
import { useToast } from '../ui/ToastContext'

type DealAction = 'accept' | 'decline' | 'cancel'

function LineSummary({
  instances,
  instanceSummaries,
  stacks,
  lookup,
}: {
  instances: string[]
  instanceSummaries?: QuietDeal['give_instance_summaries']
  stacks: Array<{ sku: string; qty: number }>
  lookup: ReadonlyMap<string, MarketItemSummary>
}) {
  if (instances.length === 0 && stacks.length === 0) {
    return <span className="text-text3">No items</span>
  }
  const labels = quietInstanceLineLabels(
    { give_instances: instances, give_instance_summaries: instanceSummaries },
    'give',
  )
  return (
    <span className="space-y-0.5">
      {stacks.map((line) => (
        <span key={line.sku} className="block">
          {itemDisplayName({ name: lookup.get(line.sku)?.name, sku: line.sku })}{' '}
          <span className="num text-text3">×{line.qty}</span>
        </span>
      ))}
      {labels.map((label, index) => (
        <span key={`${instances[index] ?? label}-${index}`} className="block truncate text-body-lg text-text2">
          <span className="num">{label}</span>
        </span>
      ))}
    </span>
  )
}

export function QuietDealsPanel({
  profileId,
  deals,
  loading,
  error,
  onRetry,
  nowMs,
  onCounter,
}: {
  profileId: string
  deals: QuietDeal[]
  loading: boolean
  error: unknown
  onRetry: () => void
  nowMs: number
  onCounter: (deal: QuietDeal) => void
}) {
  const queryClient = useQueryClient()
  const toast = useToast()
  const [confirm, setConfirm] = useState<{ deal: QuietDeal; action: DealAction } | null>(null)
  const [actionError, setActionError] = useState<unknown>(null)
  const [busyId, setBusyId] = useState<string | null>(null)
  const skus = useMemo(
    () => deals.flatMap((deal) => [...deal.give_stacks, ...deal.receive_stacks].map((line) => line.sku)),
    [deals],
  )
  const lookup = useSkuLookup(skus)

  const mutation = useMutation({
    mutationFn: async ({ deal, action }: { deal: QuietDeal; action: DealAction }) => {
      if (action === 'accept') {
        return quietApi.acceptDeal(deal.id)
      }
      if (action === 'decline') {
        return quietApi.declineDeal(deal.id)
      }
      return quietApi.cancelDeal(deal.id)
    },
    onMutate: ({ deal }) => {
      setBusyId(deal.id)
      setActionError(null)
    },
    onSuccess: (deal, { action }) => {
      invalidateVenues(queryClient)
      setBusyId(null)
      setConfirm(null)
      if (action === 'accept') {
        toast.success(
          deal.status === 'settled'
            ? `Quiet deal settled privately · cut ${formatUsd(deal.cut_cents)}.`
            : `Counterparty response: ${quietDealStatusLabel(deal.status)}.`,
          'Quiet offer updated',
        )
      } else if (action === 'decline') {
        toast.info(`Quiet offer ${shortRef(deal.id)} declined.`, 'Offer declined')
      } else {
        toast.info(`Quiet offer ${shortRef(deal.id)} cancelled.`, 'Offer cancelled')
      }
    },
    onError: (err, { action }) => {
      setBusyId(null)
      setActionError(err)
      toast.error(errorMessage(err), action === 'accept' ? 'Could not accept quiet offer' : 'Quiet action failed')
    },
  })

  if (loading) {
    return <SkeletonRows rows={4} label="Loading quiet offers…" />
  }
  if (error) {
    return <ErrorState error={error} onRetry={onRetry} />
  }
  if (deals.length === 0) {
    return (
      <EmptyState
        icon={<Inbox className="size-5" />}
        title="No Quiet offers yet"
        description="Private offers and counteroffers sent or received through Cipher appear here. Build one in the Quiet deal builder or accept a private indication."
      />
    )
  }

  return (
    <div className="space-y-3">
      <p className="flex items-center gap-2 text-body-lg leading-relaxed text-text3">
        <EyeOff className="size-3.5 text-lavender" aria-hidden />
        Counterparties are anonymized by code and archetype. Only your own profile sees these deal terms and the
        private Quiet Ledger.
      </p>
      {actionError != null && !confirm && <InlineError error={actionError} />}
      {deals.map((deal) => {
        const statusTone = quietDealStatusTone(deal.status)
        const open = ['pending_partner', 'countered', 'pending_profile'].includes(deal.status)
        const expired = open && deal.expires_at_ms <= nowMs
        const needsAnswer = quietDealNeedsAnswer(deal, profileId)
        const canAccept = quietDealCanAccept(deal, profileId)
        const canDecline =
          deal.profile_id === profileId &&
          (deal.status === 'pending_profile' || deal.status === 'countered')
        const canCancel =
          deal.profile_id === profileId && deal.status === 'pending_partner' && deal.initiator === 'profile'
        const canCounter = deal.profile_id === profileId && deal.status === 'pending_profile'
        const effectiveTopup =
          deal.status === 'countered'
            ? deal.counter_profile_topup_cents ?? deal.profile_topup_cents
            : deal.profile_topup_cents
        const busy = busyId === deal.id
        return (
          <Card key={deal.id} className={cn('space-y-3', needsAnswer && 'border-lavender-dim/30')}>
            <header className="flex flex-wrap items-start justify-between gap-3">
              <div>
                <div className="flex flex-wrap items-center gap-1.5">
                  <h3 className="font-display text-sm font-semibold text-text">{deal.label}</h3>
                  <Badge tone={statusTone}>{quietDealStatusLabel(deal.status)}</Badge>
                  <Badge tone="outline">{quietArchetypeLabel(deal.archetype)}</Badge>
                  <Badge tone={deal.initiator === 'profile' ? 'lavender' : 'info'}>
                    {deal.initiator === 'profile' ? 'You initiated' : 'Counterparty initiated'}
                  </Badge>
                </div>
                <p className="mt-0.5 flex items-center gap-1 text-micro text-text3">
                  <span title={deal.id}>{shortRef(deal.id)}</span>
                  {open && (
                    <>
                      <span aria-hidden>·</span>
                      <Clock3 className="size-3" aria-hidden />
                      {expired ? 'Expired — awaiting tick cleanup' : `expires in ${formatCountdown(deal.expires_at_ms - nowMs)}`}
                    </>
                  )}
                </p>
              </div>
              <div className="text-right text-body-lg text-text3">
                <p className="num text-xs text-text2">
                  {formatUsd(deal.give_value_cents)} → {formatUsd(deal.receive_value_cents)}
                </p>
                <p>Cipher cut {quietPctLabel(deal.cut_bps)} · {formatUsd(deal.cut_cents)}</p>
              </div>
            </header>

            <div className="grid gap-2 sm:grid-cols-2">
              <div className="rounded-card border border-line bg-bg/50 p-2.5 text-body-lg">
                <div className="mb-1.5 flex items-center justify-between">
                  <span className="micro-label text-text3">You give · {quietPctLabel(deal.give_pct_bps)}</span>
                  <span className="num text-text2">{formatUsd(deal.give_value_cents)}</span>
                </div>
                <LineSummary
                  instances={deal.give_instances}
                  instanceSummaries={deal.give_instance_summaries}
                  stacks={deal.give_stacks}
                  lookup={lookup}
                />
                <p className="num mt-1 text-micro text-text3">FVM {formatUsd(deal.give_fvm_cents)}</p>
                {effectiveTopup > 0 && (
                  <p className="num mt-1 text-lavender">+ {formatUsd(effectiveTopup)} Vault top-up</p>
                )}
              </div>
              <div className="rounded-card border border-line bg-bg/50 p-2.5 text-body-lg">
                <div className="mb-1.5 flex items-center justify-between">
                  <span className="micro-label text-text3">You receive · {quietPctLabel(deal.receive_pct_bps)}</span>
                  <span className="num text-text2">{formatUsd(deal.receive_value_cents)}</span>
                </div>
                <LineSummary
                  instances={deal.receive_instances}
                  instanceSummaries={deal.receive_instance_summaries}
                  stacks={deal.receive_stacks}
                  lookup={lookup}
                />
                <p className="num mt-1 text-micro text-text3">FVM {formatUsd(deal.receive_fvm_cents)}</p>
                {deal.counterparty_topup_cents > 0 && (
                  <p className="num mt-1 text-lavender-dim">+ {formatUsd(deal.counterparty_topup_cents)} counterparty top-up</p>
                )}
              </div>
            </div>

            {deal.status === 'countered' && deal.counter_profile_topup_cents != null && (
              <p className="rounded-control border border-lavender/30 bg-lavender/8 px-3 py-2 text-body-lg text-lavender">
                Counteroffer asks for a Vault top-up of{' '}
                <span className="num">{formatUsd(deal.counter_profile_topup_cents)}</span>.
                {deal.decline_reason ? ` ${deal.decline_reason}` : ''}
              </p>
            )}
            {deal.decline_reason && deal.status !== 'countered' && (
              <p className="rounded-control border border-loss/25 bg-loss/6 px-3 py-2 text-body-lg text-loss">
                {deal.decline_reason}
              </p>
            )}
            {deal.message && (
              <p className="rounded-control border border-line bg-bg/50 px-3 py-2 text-body-lg text-text2">
                Message: {deal.message}
              </p>
            )}
            {deal.escrow && (
              <div className="space-y-1">
                <p className="text-micro text-text3">
                  Escrow locked: <span className="num">{formatUsd(deal.escrow.locked_cash_cents)}</span> cash ·{' '}
                  {pluralize(deal.escrow.instance_ids.length, 'instance')} ·{' '}
                  {pluralize(deal.escrow.stack_lots.length, 'stack line')}
                </p>
                {deal.escrow.stack_lots.some((lot) => lot.promo_purchase) && (
                  <p className="flex flex-wrap items-center gap-1.5 text-micro text-text3">
                    <Badge tone="lavender" className="px-1.5 py-0 text-micro">
                      Promo basis
                    </Badge>
                    Promo-bought stack lots carry the capped buyback guard:{' '}
                    <span className="num text-text2">
                      {deal.escrow.stack_lots
                        .filter((lot) => lot.promo_purchase)
                        .map((lot) => `${itemDisplayName({ name: lookup.get(lot.sku)?.name, sku: lot.sku })} ×${lot.qty}`)
                        .join(', ')}
                    </span>
                  </p>
                )}
              </div>
            )}
            {deal.settlement && (
              <div className="flex flex-wrap items-center gap-x-4 gap-y-1 rounded-control border border-profit/25 bg-profit/6 px-3 py-2 text-body-lg">
                <span className="inline-flex items-center gap-1 text-profit">
                  <HandCoins className="size-3.5" aria-hidden /> Settled privately
                </span>
                <span className="text-text2">
                  Realized P&amp;L{' '}
                  <span className={cn('num', deal.settlement.realized_pnl_cents >= 0 ? 'text-profit' : 'text-loss')}>
                    {formatSignedUsd(deal.settlement.realized_pnl_cents)}
                  </span>
                </span>
                <span className="text-text3">Exposure after {deal.settlement.exposure_after}/100</span>
                {deal.settlement.counterparty_label && deal.settlement.counterparty_balance_delta_cents != null && (
                  <span className="text-text2" data-testid="quiet-settlement-counterparty">
                    {deal.settlement.counterparty_label}{' '}
                    <span className={cn('num', deal.settlement.counterparty_balance_delta_cents >= 0 ? 'text-profit' : 'text-loss')}>
                      {formatSignedUsd(deal.settlement.counterparty_balance_delta_cents)}
                    </span>
                  </span>
                )}
                {deal.settlement.profile_balance_delta_cents != null && (
                  <span className="text-text2" data-testid="quiet-settlement-profile-delta">
                    Your Vault{' '}
                    <span className={cn('num', deal.settlement.profile_balance_delta_cents >= 0 ? 'text-profit' : 'text-loss')}>
                      {formatSignedUsd(deal.settlement.profile_balance_delta_cents)}
                    </span>
                  </span>
                )}
                {deal.settlement.leak_id && <Badge tone="warn">Leak emitted</Badge>}
              </div>
            )}

            {(canAccept || canDecline || canCancel || canCounter) && !expired && (
              <footer className="flex flex-wrap items-center justify-end gap-2 border-t border-line pt-3">
                {canCancel && (
                  <Button
                    variant="ghost"
                    size="sm"
                    disabled={busy}
                    onClick={() => {
                      setActionError(null)
                      setConfirm({ deal, action: 'cancel' })
                    }}
                  >
                    Cancel offer
                  </Button>
                )}
                {canDecline && (
                  <Button
                    variant="danger"
                    size="sm"
                    disabled={busy}
                    onClick={() => {
                      setActionError(null)
                      setConfirm({ deal, action: 'decline' })
                    }}
                  >
                    Decline
                  </Button>
                )}
                {canCounter && (
                  <Button variant="secondary" size="sm" disabled={busy} onClick={() => onCounter(deal)}>
                    Counter offer
                  </Button>
                )}
                {canAccept && (
                  <Button
                    variant="success"
                    size="sm"
                    disabled={busy}
                    onClick={() => {
                      setActionError(null)
                      setConfirm({ deal, action: 'accept' })
                    }}
                  >
                    {deal.status === 'countered' ? 'Accept counter' : 'Accept offer'}
                  </Button>
                )}
              </footer>
            )}
          </Card>
        )
      })}

      <ConfirmDialog
        open={confirm != null}
        onClose={() => {
          if (!mutation.isPending) {
            setConfirm(null)
          }
        }}
        title={
          confirm?.action === 'accept'
            ? 'Accept this Quiet offer?'
            : confirm?.action === 'decline'
              ? 'Decline this Quiet offer?'
              : 'Cancel your Quiet offer?'
        }
        description={
          confirm?.action === 'accept'
            ? 'Accepting revalidates cooling-off, expiry, escrow and depth/ticket limits, then settles atomically off the public tape.'
            : confirm?.action === 'decline'
              ? 'Releases any escrow and marks the offer declined.'
              : 'Withdraws your offer and releases its escrow.'
        }
        confirmLabel={
          confirm?.action === 'accept' ? 'Accept Quiet offer' : confirm?.action === 'decline' ? 'Decline' : 'Cancel offer'
        }
        variant={confirm?.action === 'accept' ? 'success' : 'danger'}
        loading={mutation.isPending}
        onConfirm={() => {
          if (confirm) {
            mutation.mutate(confirm)
          }
        }}
      >
        {confirm && (
          <div className="space-y-2 text-xs text-text2">
            <p className="num text-text3" title={confirm.deal.id}>
              Quiet offer {shortRef(confirm.deal.id)}
            </p>
            <div className="flex justify-between">
              <span>You give / receive value</span>
              <span className="num text-text">
                {formatUsd(confirm.deal.give_value_cents)} / {formatUsd(confirm.deal.receive_value_cents)}
              </span>
            </div>
            <div className="flex justify-between">
              <span>Cipher cut</span>
              <span className="num text-text">{formatUsd(confirm.deal.cut_cents)}</span>
            </div>
            <p className="rounded-control border border-warn/30 bg-warn/8 px-3 py-2 text-body-lg text-warn">
              Private settlement: no public tape print or market impact. Exposure may rise and a leak can surface
              later. Received items get a 30-minute Market lock (available on Vault/Trade immediately).
            </p>
            {actionError != null && <InlineError error={actionError} />}
          </div>
        )}
      </ConfirmDialog>
    </div>
  )
}
