import { Link } from 'react-router-dom'
import { Clock3, Gift, Lock, Shield, Sparkles, Ticket, Zap } from 'lucide-react'

import type { ArmoryPassesView, ArmoryRotationView } from '../../api/types'
import { formatQty, formatUsd } from '../../lib/format'
import { Badge } from '../ui/Badge'
import { Countdown } from '../ui/Countdown'
import { ProgressBar } from '../ui/ProgressBar'

export function RotationHero({
  rotation,
  credits,
  passes,
  offerCount,
  previewLeadDays,
  worldTimeMs,
}: {
  rotation: ArmoryRotationView
  credits: number
  passes: ArmoryPassesView
  offerCount: number
  previewLeadDays: number
  worldTimeMs: number
}) {
  const elapsed = Math.max(0, worldTimeMs - rotation.started_at_ms)
  const span = Math.max(1, rotation.ends_at_ms - rotation.started_at_ms)
  const progress = Math.min(100, Math.round((elapsed / span) * 100))
  const previewActive = previewLeadDays > 0
  const creditsPerPass = passes.credits_per_pass
  const xpPerCredit = passes.xp_per_credit
  const passPriceCents = passes.pass_price_cents
  const rotationWeeks = rotation.rotation_weeks
  const rotationOffers = offerCount

  return (
    <section className="relative overflow-hidden rounded-panel border border-lavender/25 bg-surface shadow-card">
      <div
        aria-hidden
        className="pointer-events-none absolute inset-0"
        style={{
          background:
            'radial-gradient(70% 130% at 8% 0%, rgba(128,108,245,0.20), transparent 58%), radial-gradient(60% 110% at 92% 10%, rgba(183,167,255,0.14), transparent 62%), linear-gradient(125deg, #1c1a24 0%, #100f14 55%, #221f2c 100%)',
        }}
      />
      <div className="relative grid gap-5 p-5 lg:grid-cols-[minmax(0,1fr)_420px] lg:items-center lg:p-6">
        <div className="flex items-start gap-4">
          <span className="flex size-12 shrink-0 items-center justify-center rounded-2xl border border-lavender/40 bg-lavender/12 text-lavender shadow-[0_0_32px_-10px_rgba(128,108,245,0.85)]">
            <Shield className="size-6" aria-hidden />
          </span>
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-2">
              <p className="micro-label text-lavender/85">Armory rotation #{rotation.rotation_index}</p>
              <Badge tone="lavender">{rotationWeeks}-week cycle</Badge>
              <Badge tone="outline">{rotationOffers} themed offers</Badge>
            </div>
            <h1 className="mt-1.5 font-display text-2xl font-bold tracking-tight text-text sm:text-3xl">
              <span className="text-gradient-brand">{rotation.theme}</span>
            </h1>
            <p className="mt-2 max-w-2xl text-xs leading-relaxed text-text2">
              The Armory rotates {rotationOffers} deterministic offers every {rotationWeeks} game weeks. Activate up to{' '}
              {passes.max_active_passes} passes at {formatUsd(passPriceCents)} each; every{' '}
              {formatQty(xpPerCredit)} XP you earn advances all active passes and mints 1 Armory Credit, up to{' '}
              {creditsPerPass} credits per pass. The final credit completes a pass and frees its slot. Redeem
              credits for themed items — each redemption mints reward-locked stock and feeds supply pressure into the
              live market.
            </p>
            <div className="mt-3 flex flex-wrap items-center gap-2">
              <span className="inline-flex items-center gap-1.5 rounded-full border border-line bg-bg/60 px-2.5 py-1 text-[11px] text-text2">
                <Clock3 className="size-3.5 text-lavender" aria-hidden />
                Rotation ends in{' '}
                <Countdown
                  targetMs={rotation.ends_at_ms}
                  nowMs={worldTimeMs}
                  className="text-xs font-semibold text-text"
                />
              </span>
              <span className="inline-flex items-center gap-1.5 rounded-full border border-line bg-bg/60 px-2.5 py-1 text-[11px] text-text2">
                <Ticket className="size-3.5 text-lavender-dim" aria-hidden />
                Pass credits cap: {creditsPerPass} per pass
              </span>
            </div>
            {previewActive ? (
              <p className="mt-3 flex items-start gap-1.5 text-[11px] leading-relaxed text-lavender-dim">
                <Sparkles className="mt-0.5 size-3.5 shrink-0" aria-hidden />
                Rotation preview active via Hana Sato’s Armory perk — your network reveals upcoming rotation themes up
                to {previewLeadDays} day{previewLeadDays === 1 ? '' : 's'} before rollover.
              </p>
            ) : (
              <p className="mt-3 flex flex-wrap items-center gap-2 rounded-xl border border-line bg-bg/45 px-3 py-2 text-[11px] leading-relaxed text-text3">
                <Lock className="size-3.5 shrink-0 text-warn" aria-hidden />
                <span>
                  Next rotation preview is locked. Build trust with Hana Sato in the Network to preview Armory
                  rotation themes early and see EV guidance before rollover.
                </span>
                <Link to="/network" className="font-semibold whitespace-nowrap text-lavender-dim underline">
                  Open Network
                </Link>
              </p>
            )}
          </div>
        </div>

        <div className="space-y-3 rounded-2xl border border-line bg-bg/55 p-4 backdrop-blur">
          <div className="flex items-end justify-between gap-3">
            <div>
              <p className="micro-label flex items-center gap-1.5 text-text3">
                <Zap className="size-3.5 text-lavender" aria-hidden /> Armory Credits
              </p>
              <p className="num mt-1 font-display text-4xl leading-none font-bold text-lavender">
                {formatQty(credits)}
              </p>
              <p className="mt-1 text-[10px] text-text3">Credits never expire · spent credits are non-refundable</p>
            </div>
            <div className="text-right">
              <p className="text-[10px] tracking-wide text-text3 uppercase">Active passes</p>
              <p className="num mt-1 font-display text-2xl font-bold text-text">
                {passes.active_count}
                <span className="text-sm font-normal text-text3"> / {passes.max_active_passes}</span>
              </p>
              <div className="mt-1.5 flex justify-end gap-1" aria-hidden>
                {Array.from({ length: passes.max_active_passes }).map((_, index) => (
                  <span
                    key={index}
                    className={
                      index < passes.active_count
                        ? 'h-2 w-4 rounded-sm bg-lavender shadow-[0_0_8px_rgba(128,108,245,0.7)]'
                        : 'h-2 w-4 rounded-sm bg-white/10'
                    }
                  />
                ))}
              </div>
            </div>
          </div>
          <div>
            <div className="mb-1 flex items-center justify-between text-[10px] text-text3">
              <span className="flex items-center gap-1">
                <Gift className="size-3" aria-hidden /> Rotation timeline
              </span>
              <span className="num">{progress}% elapsed</span>
            </div>
            <ProgressBar value={progress} max={100} tone="lavender" size="sm" />
          </div>
          <div className="grid grid-cols-3 gap-2 text-center">
            <div className="rounded-xl border border-line bg-surface/60 px-2 py-2">
              <p className="text-micro tracking-wide text-text3 uppercase">Free slots</p>
              <p className="num mt-0.5 text-sm font-semibold text-lavender-dim">{passes.free_slots}</p>
            </div>
            <div className="rounded-xl border border-line bg-surface/60 px-2 py-2">
              <p className="text-micro tracking-wide text-text3 uppercase">Pass price</p>
              <p className="num mt-0.5 text-sm font-semibold text-text">{formatUsd(passPriceCents)}</p>
            </div>
            <div className="rounded-xl border border-line bg-surface/60 px-2 py-2">
              <p className="text-micro tracking-wide text-text3 uppercase">XP / credit</p>
              <p className="num mt-0.5 text-sm font-semibold text-text">{xpPerCredit}</p>
            </div>
          </div>
        </div>
      </div>
    </section>
  )
}
