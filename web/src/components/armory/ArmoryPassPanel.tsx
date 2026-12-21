import { useState } from 'react'
import { useMutation, useQueryClient } from '@tanstack/react-query'
import { CheckCircle2, Plus, ShieldCheck, Sparkles, Ticket } from 'lucide-react'

import { errorMessage } from '../../api/client'
import { armoryApi } from '../../api/endpoints'
import type { ArmoryPass, ArmoryPassesView } from '../../api/types'
import { passProgress, passSlotLabel } from '../../lib/armory'
import { cn } from '../../lib/cn'
import { formatQty, formatUsd, formatWorldTime } from '../../lib/format'
import { invalidateArmory } from '../../lib/invalidation'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Panel } from '../ui/Card'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { ProgressBar } from '../ui/ProgressBar'
import { InlineError } from '../ui/States'
import { useToast } from '../ui/ToastContext'

export function ArmoryPassPanel({
  passes,
  credits,
  vaultBalanceCents,
}: {
  passes: ArmoryPassesView
  credits: number
  vaultBalanceCents: number
}) {
  const queryClient = useQueryClient()
  const toast = useToast()
  const [confirmOpen, setConfirmOpen] = useState(false)
  const [actionError, setActionError] = useState<unknown>(null)

  const activePasses = passes.passes.filter((pass) => !pass.completed)
  const completedPasses = passes.passes.filter((pass) => pass.completed)
  const full = passes.active_count >= passes.max_active_passes
  const canAfford = vaultBalanceCents >= passes.pass_price_cents
  const disabledReason = full
    ? `All ${passes.max_active_passes} pass slots are active. Complete a pass or wait for it to reach ${passes.credits_per_pass} credits to free a slot.`
    : !canAfford
      ? `Insufficient Vault Balance — you need ${formatUsd(passes.pass_price_cents - vaultBalanceCents)} more.`
      : null

  const mutation = useMutation({
    mutationFn: async () => armoryApi.buyPass(),
    onSuccess: (result) => {
      invalidateArmory(queryClient)
      setConfirmOpen(false)
      setActionError(null)
      toast.success(
        `Pass ${result.pass.id} activated. Every ${formatQty(passes.xp_per_credit)} XP now earns Armory Credits until ${passes.credits_per_pass} credits.`,
        'Armory Pass active',
      )
    },
    onError: (error) => {
      setActionError(error)
      toast.error(errorMessage(error), 'Could not activate pass')
    },
  })

  return (
    <Panel
      tone="lavender"
      icon={<Ticket className="size-4" />}
      title="Armory Passes"
      subtitle={`${passSlotLabel(passes.active_count, passes.max_active_passes)} · ${passes.credits_per_pass} credits per pass · 1 credit / ${passes.xp_per_credit} XP`}
      action={
        <div className="flex items-center gap-2">
          <Badge tone="lavender" className="hidden sm:inline-flex">
            {formatQty(credits)} credits available
          </Badge>
          <Button
            variant="primary"
            size="sm"
            leftIcon={<Plus className="size-3.5" />}
            disabled={Boolean(disabledReason) || mutation.isPending}
            title={disabledReason ?? undefined}
            onClick={() => {
              setActionError(null)
              setConfirmOpen(true)
            }}
          >
            Activate pass — {formatUsd(passes.pass_price_cents)}
          </Button>
        </div>
      }
    >
      <div className="space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-line bg-bg/40 px-3 py-2.5">
          <div className="flex items-center gap-3">
            <div className="flex items-center gap-1" aria-hidden>
              {Array.from({ length: passes.max_active_passes }).map((_, index) => (
                <span
                  key={index}
                  className={cn(
                    'flex size-6 items-center justify-center rounded-lg border text-[10px] font-bold',
                    index < passes.active_count
                      ? 'border-lavender/50 bg-lavender/15 text-lavender'
                      : 'border-line text-text3',
                  )}
                >
                  {index + 1}
                </span>
              ))}
            </div>
            <div>
              <p className="font-display text-xs font-semibold text-text">
                {passes.active_count === 0
                  ? 'No active passes'
                  : `${activePasses.length} active pass${activePasses.length === 1 ? '' : 'es'}`}
              </p>
              <p className="text-[10px] text-text3">
                Passes run in parallel: any XP earned after activation advances every active pass.
              </p>
            </div>
          </div>
          <div className="flex items-center gap-2 text-[11px] text-text3">
            <span>
              Free slots: <span className="num text-text2">{passes.free_slots}</span>
            </span>
            <span className="text-line-strong">|</span>
            <span>
              Full pass XP target: <span className="num text-text2">{formatQty(passes.xp_target)}</span>
            </span>
          </div>
        </div>

        {disabledReason && (
          <p className="rounded-control border border-warn/30 bg-warn/8 px-3 py-2 text-[11px] text-warn">
            {disabledReason}
          </p>
        )}

        {activePasses.length === 0 ? (
          <div className="rounded-xl border border-dashed border-line-strong px-4 py-6 text-center">
            <p className="flex items-center justify-center gap-1.5 font-display text-sm font-semibold text-text">
              <Sparkles className="size-4 text-lavender" aria-hidden /> Start earning Armory Credits
            </p>
            <p className="mx-auto mt-1 max-w-md text-[11px] leading-relaxed text-text3">
              Activate a pass for {formatUsd(passes.pass_price_cents)} from Vault Balance. Every{' '}
              {formatQty(passes.xp_per_credit)} XP from quests, contracts, trades, openings, trade-ups and crafts
              earns 1 credit, up to {passes.credits_per_pass} credits per pass — then the pass retires and frees its
              slot automatically.
            </p>
          </div>
        ) : (
          <div className="grid gap-2 sm:grid-cols-2 xl:grid-cols-3">
            {activePasses.map((pass) => (
              <PassCard key={pass.id} pass={pass} passes={passes} />
            ))}
          </div>
        )}

        {completedPasses.length > 0 && (
          <section className="space-y-2">
            <div className="flex items-center justify-between">
              <h3 className="micro-label flex items-center gap-1.5 text-text3">
                <CheckCircle2 className="size-3.5 text-profit" aria-hidden /> Completed passes ({completedPasses.length})
              </h3>
              <span className="text-[10px] text-text3">Slot freed automatically at {passes.credits_per_pass} credits</span>
            </div>
            <div className="grid gap-2 sm:grid-cols-2 xl:grid-cols-3">
              {completedPasses.slice(0, 6).map((pass) => (
                <PassCard key={pass.id} pass={pass} passes={passes} completed />
              ))}
            </div>
          </section>
        )}
      </div>

      <ConfirmDialog
        open={confirmOpen}
        onClose={() => {
          if (!mutation.isPending) {
            setConfirmOpen(false)
            setActionError(null)
          }
        }}
        title="Activate an Armory Pass?"
        description="The pass price is debited from Vault Balance immediately and is non-refundable. Credits minted by the pass never expire."
        confirmLabel={`Pay ${formatUsd(passes.pass_price_cents)} & activate`}
        variant="primary"
        loading={mutation.isPending}
        disabled={Boolean(disabledReason)}
        onConfirm={() => {
          setActionError(null)
          mutation.mutate()
        }}
      >
        <div className="space-y-2 text-xs">
          <div className="flex justify-between">
            <span className="text-text3">Pass price</span>
            <span className="num font-semibold text-lavender">{formatUsd(passes.pass_price_cents)}</span>
          </div>
          <div className="flex justify-between">
            <span className="text-text3">Vault Balance</span>
            <span className="num text-text">{formatUsd(vaultBalanceCents)}</span>
          </div>
          <div className="flex justify-between border-t border-line pt-1.5">
            <span className="text-text3">Vault Balance after</span>
            <span className={cn('num font-semibold', canAfford ? 'text-text' : 'text-loss')}>
              {formatUsd(vaultBalanceCents - passes.pass_price_cents)}
            </span>
          </div>
          <ul className="space-y-1 rounded-control border border-line bg-bg/50 px-3 py-2 text-[11px] leading-relaxed text-text2">
            <li className="flex items-start gap-1.5">
              <ShieldCheck className="mt-0.5 size-3.5 shrink-0 text-profit" aria-hidden />
              Earns 1 Armory Credit per {formatQty(passes.xp_per_credit)} XP, capped at {passes.credits_per_pass}{' '}
              credits ({formatQty(passes.xp_target)} XP).
            </li>
            <li className="flex items-start gap-1.5">
              <ShieldCheck className="mt-0.5 size-3.5 shrink-0 text-profit" aria-hidden />
              Advances in parallel with your other {passes.active_count} active pass{passes.active_count === 1 ? '' : 'es'}.
            </li>
            <li className="flex items-start gap-1.5">
              <ShieldCheck className="mt-0.5 size-3.5 shrink-0 text-profit" aria-hidden />
              Completing all {passes.credits_per_pass} credits retires the pass and frees its slot.
            </li>
          </ul>
          {actionError != null && <InlineError error={actionError} />}
        </div>
      </ConfirmDialog>
    </Panel>
  )
}

function PassCard({
  pass,
  passes,
  completed = false,
}: {
  pass: ArmoryPass
  passes: ArmoryPassesView
  completed?: boolean
}) {
  const progress = passProgress(pass, passes.credits_per_pass, passes.xp_target)
  return (
    <article
      className={cn(
        'rounded-xl border p-3',
        completed ? 'border-profit/25 bg-profit/[0.04]' : 'border-line bg-bg/45',
      )}
    >
      <header className="flex items-start justify-between gap-2">
        <div>
          <p className="flex items-center gap-1.5 font-display text-xs font-semibold text-text">
            <Ticket className={cn('size-3.5', completed ? 'text-profit' : 'text-lavender')} aria-hidden />
            {pass.id}
          </p>
          <p className="mt-0.5 text-[10px] text-text3">
            Activated {formatWorldTime(pass.activated_at_ms)} · rotation #{pass.rotation_index}
          </p>
        </div>
        <Badge tone={completed ? 'profit' : 'lavender'} className="gap-1">
          {completed && <CheckCircle2 className="size-3" aria-hidden />}
          {completed ? 'Completed · slot freed' : 'Active'}
        </Badge>
      </header>
      <div className="mt-2.5 space-y-2">
        <div>
          <div className="flex items-center justify-between text-[10px] text-text3">
            <span>Credits earned</span>
            <span className="num text-text2">
              {progress.creditsEarned} / {progress.creditsCap} credits
            </span>
          </div>
          <ProgressBar
            value={progress.creditsEarned}
            max={progress.creditsCap}
            tone={completed ? 'profit' : 'lavender'}
            size="sm"
            className="mt-1"
          />
        </div>
        <div>
          <div className="flex items-center justify-between text-[10px] text-text3">
            <span>XP progress</span>
            <span className="num text-text2">
              {formatQty(progress.xpProgress)} / {formatQty(progress.xpTarget)} XP
            </span>
          </div>
          <ProgressBar value={progress.xpProgress} max={progress.xpTarget} tone="lavender-dim" size="xs" className="mt-1" />
        </div>
        <p className="text-[10px] text-text3">
          {completed
            ? pass.completed_at_ms
              ? `Completed ${formatWorldTime(pass.completed_at_ms)} — ${progress.creditsCap} credits granted.`
              : `${progress.creditsCap} credits granted.`
            : `${progress.remainingCredits} credit${progress.remainingCredits === 1 ? '' : 's'} remaining on this pass.`}
        </p>
      </div>
    </article>
  )
}
