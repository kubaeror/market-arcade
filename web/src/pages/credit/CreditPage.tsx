import { Link } from 'react-router-dom'
import { ArrowLeft, CreditCard, Info, ShieldAlert, Sparkles } from 'lucide-react'

import { useCreditHistory, useCreditSummary } from '../../hooks/creditQueries'
import { useInventory } from '../../hooks/queries'
import { useWorldNow } from '../../hooks/useWorldNow'
import { formatDuration, formatRateBps, formatUsd, formatWorldTime, humanizeKey } from '../../lib/format'
import { formatLtvPercent } from '../../lib/credit'
import { ActiveLoanPanel } from '../../components/credit/ActiveLoanPanel'
import { BorrowPanel } from '../../components/credit/BorrowPanel'
import { CollateralManager } from '../../components/credit/CollateralManager'
import { CreditHistoryPanel } from '../../components/credit/CreditHistoryPanel'
import { CreditSummaryCards } from '../../components/credit/CreditSummaryCards'
import { PageHeader } from '../../components/layout/PageHeader'
import { PageShell } from '../../components/layout/PageShell'
import { Badge } from '../../components/ui/Badge'
import { SectionHeading } from '../../components/ui/SectionHeading'
import { Skeleton, SkeletonRows } from '../../components/ui/Skeleton'
import { ErrorState } from '../../components/ui/States'

export function CreditPage() {
  const summaryQuery = useCreditSummary(true)
  const historyQuery = useCreditHistory(true)
  const inventoryQuery = useInventory(true)
  const worldNow = useWorldNow()
  const summary = summaryQuery.data?.summary

  if (summaryQuery.isLoading && !summary) {
    return (
      <PageShell width="reading">
        <div className="panel-surface h-36 animate-pulse" aria-hidden />
        <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-4">
          {Array.from({ length: 4 }).map((_, index) => (
            <Skeleton key={index} className="h-28 rounded-card" />
          ))}
        </div>
        <div className="panel-surface p-4">
          <SkeletonRows rows={6} label="Loading credit summary…" />
        </div>
      </PageShell>
    )
  }

  if (summaryQuery.isError || !summary) {
    return (
      <PageShell width="reading">
        <ErrorState
          error={summaryQuery.error ?? new Error('Credit summary unavailable')}
          title="Credit unavailable"
          onRetry={() => void summaryQuery.refetch()}
        />
      </PageShell>
    )
  }

  const rates = summary.rates
  const inventoryItems = inventoryQuery.data?.items ?? []
  const hasLoan = Boolean(summary.loan)

  return (
    <PageShell width="reading">
      <nav aria-label="Breadcrumb" className="flex items-center gap-1.5 text-micro text-text3">
        <Link
          to="/portfolio"
          className="inline-flex items-center gap-1 text-text2 transition-colors hover:text-lavender-dim"
        >
          <ArrowLeft className="size-3.5" aria-hidden /> Portfolio
        </Link>
        <span aria-hidden>/</span>
        <span>Credit</span>
      </nav>

      <PageHeader
        hero
        icon={<CreditCard className="size-5" aria-hidden />}
        eyebrow="VAULT730 Credit · Inventory Lombard"
        title="Borrow Vault Balance against your skins."
        subtitle={
          <>
            Pledge inventory unlocked on Vault/Trade as collateral, borrow up to{' '}
            {formatLtvPercent(rates.effective_max_ltv_bps)} of its haircut value, and manage your
            LTV before margin calls. Pledged items stay yours and remain in net worth, but are
            locked in place until the loan is repaid.
          </>
        }
        badges={
          <>
            <Badge tone="lavender">{formatRateBps(rates.effective_daily_rate_bps)} / day</Badge>
            <Badge tone="info">
              Origination fee {formatRateBps(rates.origination_fee_bps)}
            </Badge>
            <Badge tone="neutral">
              Grace {formatDuration(rates.grace_period_ms)} · Liquidate at{' '}
              {formatLtvPercent(rates.liquidation_ltv_bps)}
            </Badge>
            {hasLoan ? (
              <Badge tone="warn" dot>
                Active loan
              </Badge>
            ) : (
              <Badge tone="profit" dot>
                No active loan
              </Badge>
            )}
          </>
        }
      >
        <div className="max-w-md rounded-card border border-line bg-bg/45 p-3 text-micro">
          <div className="flex items-center justify-between gap-2">
            <span className="text-text3">Vault Balance</span>
            <span className="num text-sm font-semibold text-lavender">
              {formatUsd(summary.balance_vault_cents)}
            </span>
          </div>
          <div className="mt-1.5 flex items-center justify-between gap-2">
            <span className="text-text3">Pledged collateral</span>
            <span className="num text-xs font-semibold text-text">
              {formatUsd(summary.collateral_value_cents)}
            </span>
          </div>
          <div className="mt-1.5 flex items-center justify-between gap-2">
            <span className="text-text3">Current LTV</span>
            <span className="num text-xs font-semibold text-text">
              {hasLoan ? formatLtvPercent(summary.ltv_bps) : '—'}
            </span>
          </div>
          <div className="mt-2 border-t border-line pt-2 text-micro leading-relaxed text-text3">
            Loans disburse Vault Balance and are repaid from Vault Balance only. Borrowing is not
            external inflow; interest and fees reduce net worth and League Score.
          </div>
        </div>
      </PageHeader>

      <CreditSummaryCards summary={summary} />

      {hasLoan && summary.loan ? (
        <>
          <ActiveLoanPanel summary={summary} worldNow={worldNow} />
          <CollateralManager
            summary={summary}
            inventoryItems={inventoryItems}
            worldTimeMs={worldNow}
          />
        </>
      ) : (
        <>
          <BorrowPanel
            summary={summary}
            inventoryItems={inventoryItems}
            inventoryLoading={inventoryQuery.isLoading && !inventoryQuery.data}
            worldTimeMs={worldNow}
          />
          <section className="panel-surface overflow-hidden">
            <header className="flex items-center gap-2.5 border-b border-line px-4 py-3">
              <SectionHeading
                size="sm"
                icon={<Info className="size-4" aria-hidden />}
                title="No active loan — eligibility & terms"
                subtitle="Every non-retired profile can borrow once per loan against eligible inventory"
              />
            </header>
            <div className="grid gap-3 p-4 text-xs md:grid-cols-3">
              <div className="rounded-card border border-line bg-bg/40 p-3">
                <p className="flex items-center gap-1.5 font-display text-xs font-semibold text-text">
                  <Sparkles className="size-3.5 text-lavender" aria-hidden /> Eligibility
                </p>
                <p className="mt-1.5 leading-relaxed text-text2">
                  Collateral must be owned inventory that is unlocked on Vault/Trade, unlisted and not escrowed in
                  another order or lot. Stacks pledge whole units; unique skins pledge individual
                  instances. Pledged items are locked across Market, VAULT730, Exchange, Quiet,
                  containers, trade-ups and sticker craft.
                </p>
              </div>
              <div className="rounded-card border border-line bg-bg/40 p-3">
                <p className="flex items-center gap-1.5 font-display text-xs font-semibold text-text">
                  <CreditCard className="size-3.5 text-lavender-dim" aria-hidden /> Terms
                </p>
                <dl className="mt-1.5 space-y-1.5 text-micro">
                  <TermRow label="Max LTV" value={formatLtvPercent(rates.effective_max_ltv_bps)} />
                  <TermRow label="Daily rate" value={`${formatRateBps(rates.effective_daily_rate_bps)} / day`} />
                  <TermRow label="Origination fee" value={formatRateBps(rates.origination_fee_bps)} />
                  <TermRow label="Margin call" value={formatLtvPercent(rates.margin_call_ltv_bps)} />
                  <TermRow label="Liquidation" value={formatLtvPercent(rates.liquidation_ltv_bps)} />
                  <TermRow label="Grace period" value={formatDuration(rates.grace_period_ms)} />
                  <TermRow label="Liquidation haircut" value={formatRateBps(rates.liquidation_discount_bps)} />
                  <TermRow label="Difficulty tier" value={humanizeKey(rates.difficulty)} />
                </dl>
              </div>
              <div className="rounded-card border border-warn/25 bg-warn/[0.045] p-3">
                <p className="flex items-center gap-1.5 font-display text-xs font-semibold text-warn">
                  <ShieldAlert className="size-3.5" aria-hidden /> Risk disclosure
                </p>
                <p className="mt-1.5 leading-relaxed text-text2">
                  If LTV reaches {formatLtvPercent(rates.margin_call_ltv_bps)} you enter a margin
                  call with {formatDuration(rates.grace_period_ms)} of game time to add collateral
                  or repay. At {formatLtvPercent(rates.liquidation_ltv_bps)} or after grace expiry,
                  the House Liquidation Desk sells pledged items at{' '}
                  {formatRateBps(rates.liquidation_discount_bps)} discount (public LIQUIDATION
                  prints) to repay interest then principal and refunds any excess.
                </p>
                <p className="mt-1.5 text-micro text-text3">
                  House credit pool: {formatUsd(rates.house_available_cents)} available of{' '}
                  {formatUsd(rates.house_credit_budget_cents)}. Tightening starts at{' '}
                  {formatLtvPercent(rates.utilization_tighten_threshold_bps)} utilization.
                </p>
              </div>
            </div>
          </section>
        </>
      )}

      {historyQuery.isError && !historyQuery.data ? (
        <ErrorState
          error={historyQuery.error}
          title="Credit history unavailable"
          onRetry={() => void historyQuery.refetch()}
          compact
        />
      ) : (
        <CreditHistoryPanel
          entries={historyQuery.data?.items ?? []}
          loading={historyQuery.isLoading && !historyQuery.data}
        />
      )}

      <p className="px-1 text-micro leading-relaxed text-text3">
        Credit values, limits, haircuts, previews, interest and liquidation outcomes are computed
        by the Rust engine at world time {formatWorldTime(worldNow)}. All amounts are simulated.
      </p>
    </PageShell>
  )
}

function TermRow({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex items-center justify-between gap-2">
      <dt className="text-text3">{label}</dt>
      <dd className="num font-medium text-text">{value}</dd>
    </div>
  )
}
