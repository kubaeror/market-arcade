import { useMemo } from 'react'
import { Link } from 'react-router-dom'
import { ArrowRight, Briefcase, CreditCard, Lock } from 'lucide-react'

import type { InventoryItem } from '../../../api/types'
import { shortRef } from '../../../lib/actorLabels'
import { useCreditSummary } from '../../../hooks/creditQueries'
import { formatLtvPercent } from '../../../lib/credit'
import { formatPercentBps, formatUsd } from '../../../lib/format'
import { isListedOrEscrowed, isLockedOnAnyPlatform } from '../../../lib/locks'
import { buttonClasses } from '../../ui/buttonClasses'
import { Panel } from '../../ui/Card'
import { SkeletonRows } from '../../ui/Skeleton'
import { ShortcutLink, SmallStat } from './overviewParts'

export function OverviewSidePanels({
  items,
  worldTimeMs = 0,
}: {
  items: InventoryItem[]
  worldTimeMs?: number
}) {
  const creditQuery = useCreditSummary(true)
  const credit = creditQuery.data?.summary
  const lockedListed = useMemo(() => {
    const locked = items.filter(
      (item) => !isListedOrEscrowed(item) && isLockedOnAnyPlatform(item, worldTimeMs),
    )
    const listed = items.filter(isListedOrEscrowed)
    const lockedValue = locked.reduce((sum, item) => sum + item.value_cents, 0)
    const listedValue = listed.reduce((sum, item) => sum + item.value_cents, 0)
    return { locked, listed, lockedValue, listedValue }
  }, [items, worldTimeMs])

  return (
    <div className="min-w-0 space-y-4">
          <Panel
            title="Credit & Lombard"
            subtitle="Borrow Vault Balance against pledged inventory"
            icon={<CreditCard className="size-4" aria-hidden />}
            tone="lavender"
            action={
              <Link
                to="/credit"
                className="inline-flex items-center gap-1 text-[11px] text-lavender hover:underline"
              >
                Open Credit <ArrowRight className="size-3" aria-hidden />
              </Link>
            }
          >
            {creditQuery.isLoading && !credit ? (
              <SkeletonRows rows={4} label="Loading credit summary…" />
            ) : credit ? (
              <div className="space-y-3">
                <div className="grid grid-cols-2 gap-2 text-[11px]">
                  <SmallStat label="Credit limit" value={formatUsd(credit.credit_limit_cents)} />
                  <SmallStat label="Available credit" value={formatUsd(credit.available_credit_cents)} />
                  <SmallStat label="Collateral value" value={formatUsd(credit.collateral_value_cents)} />
                  <SmallStat
                    label="Current LTV"
                    value={credit.loan ? formatLtvPercent(credit.ltv_bps) : '—'}
                    tone={
                      credit.loan && credit.loan.grace_active ? 'loss' : 'default'
                    }
                  />
                </div>
                {credit.loan ? (
                  <p className="rounded-card border border-warn/25 bg-warn/[0.05] px-3 py-2 text-[11px] text-warn">
                    Active loan <span title={credit.loan.id}>{shortRef(credit.loan.id)}</span>:{' '}
                    payoff {formatUsd(credit.loan.debt_cents)} · LTV{' '}
                    {formatLtvPercent(credit.loan.ltv_bps)}
                    {credit.loan.grace_active ? ' · margin-call grace active' : ''}.
                  </p>
                ) : (
                  <p className="rounded-card border border-line bg-bg/40 px-3 py-2 text-[11px] text-text3">
                    No active loan. Pledge eligible inventory up to{' '}
                    {formatLtvPercent(credit.rates.effective_max_ltv_bps)} of haircut value and
                    borrow Vault Balance at {formatPercentBps(credit.rates.effective_daily_rate_bps, { signed: false })} / day.
                  </p>
                )}
                <Link
                  to="/credit"
                  className={buttonClasses('primary', 'sm')}
                >
                  <CreditCard className="size-3.5" aria-hidden />{' '}
                  {credit.loan ? 'Manage loan & repay' : 'Borrow against inventory'}
                </Link>
              </div>
            ) : (
              <p className="text-[11px] text-text3">Credit summary unavailable.</p>
            )}
          </Panel>

          <Panel
            title="Locked & listed"
            subtitle="Market and Vault/Trade locks plus escrowed listings"
            icon={<Lock className="size-4" aria-hidden />}
          >
            <div className="grid grid-cols-2 gap-2 text-[11px]">
              <SmallStat
                label="Locked (any platform)"
                value={`${lockedListed.locked.length} · ${formatUsd(lockedListed.lockedValue)}`}
              />
              <SmallStat
                label="Listed / escrowed"
                value={`${lockedListed.listed.length} · ${formatUsd(lockedListed.listedValue)}`}
              />
            </div>
            <p className="mt-2 text-[11px] leading-relaxed text-text3">
              Market locks block Market only; Vault/Trade locks block Vault/Trade only. Purchase
              locks last 30 game minutes; reward, container, trade-up and Armory items use a 6h
              lock (scaled by macro trade-hold policies). Listed items sit in escrow until their
              order fills or cancels.
            </p>
          </Panel>

          <Panel
            title="Shortcuts"
            subtitle="Everything connected to your profile"
            icon={<Briefcase className="size-4" aria-hidden />}
          >
            <div className="grid gap-2 sm:grid-cols-2">
              <ShortcutLink to="/credit" label="Credit / Lombard" hint="Borrow, repay, LTV" />
              <ShortcutLink to="/office" label="Trader office" hint="Cosmetic HQ & guestbook" />
              <ShortcutLink to="/journal" label="Trade journal" hint="Tags, notes, CSV" />
              <ShortcutLink to="/replay" label="Tape replay" hint="Scrub history" />
              <ShortcutLink to="/screener" label="Screener" hint="Saved screens & alerts" />
              <ShortcutLink to="/predictions" label="Predictions" hint="YES/NO markets" />
            </div>
          </Panel>
    </div>
  )
}
