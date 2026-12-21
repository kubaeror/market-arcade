import { useMemo, type ReactNode } from 'react'
import { Link } from 'react-router-dom'
import {
  ArrowRight,
  BarChart3,
  Briefcase,
  Coins,
  CreditCard,
  Lock,
  PieChart as PieIcon,
  TrendingUp,
  Wallet,
} from 'lucide-react'

import { useCreditSummary } from '../../hooks/creditQueries'
import { usePredictionPositions } from '../../hooks/predictionsQueries'
import {
  useInventory,
  useMarketTape,
  useMe,
} from '../../hooks/queries'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { cn } from '../../lib/cn'
import {
  formatPercentBps,
  formatQty,
  formatSignedUsd,
  formatUsd,
  formatWorldTime,
} from '../../lib/format'
import { formatLtvPercent } from '../../lib/credit'
import { VENUE_LABEL, VENUE_TONE } from '../../lib/news'
import { Badge } from '../ui/Badge'
import { buttonClasses } from '../ui/Button'
import { Panel } from '../ui/Card'
import { DonutChart } from '../ui/DonutChart'
import { ItemImage } from '../ui/ItemImage'
import { SkeletonRows } from '../ui/Skeleton'
import { EmptyState, ErrorState } from '../ui/States'
import { Table, TBody, TD, TH, THead, TR } from '../ui/Table'
import { Usd } from '../ui/Usd'

const ALLOCATION_COLORS = [
  '#39d0c3',
  '#f5c451',
  '#5ba8ff',
  '#3ddc97',
  '#f5a524',
  '#ff6b6b',
  '#a78bfa',
  '#f472b6',
]

function derivedRoiBps(netWorthCents: number, externalInflowsCents: number): number | null {
  if (externalInflowsCents <= 0) {
    return null
  }
  return Math.round(((netWorthCents - externalInflowsCents) * 10_000) / externalInflowsCents)
}

export function OverviewTab() {
  const meQuery = useMe(true)
  const inventoryQuery = useInventory(true)
  const creditQuery = useCreditSummary(true)
  const positionsQuery = usePredictionPositions(true)
  const me = meQuery.data
  const profileId = me?.id ?? ''
  const tapeQuery = useMarketTape({ actor: profileId || undefined, limit: 12 }, Boolean(profileId))
  const tapeItems = useMemo(
    () => (tapeQuery.data?.items ?? []).slice(0, 10),
    [tapeQuery.data?.items],
  )
  const tapeSkus = useMemo(() => {
    const unique = [...new Set(tapeItems.map((entry) => entry.sku))]
    return unique.slice(0, 12)
  }, [tapeItems])
  const tapeLookup = useSkuLookup(tapeSkus)

  const inventory = inventoryQuery.data
  const items = useMemo(() => inventory?.items ?? [], [inventory?.items])
  const inventoryValue = inventory?.total_value_cents ?? 0
  const unrealized = inventory?.total_pnl_cents ?? 0
  const predictionValue = positionsQuery.data?.total_value_cents ?? 0
  const credit = creditQuery.data?.summary

  const allocation = useMemo(() => {
    const groups = new Map<string, number>()
    for (const item of items) {
      const label = item.category_name || item.category || 'Other'
      groups.set(label, (groups.get(label) ?? 0) + item.value_cents)
    }
    return [...groups.entries()]
      .map(([label, value]) => ({ label, value }))
      .sort((a, b) => b.value - a.value)
      .slice(0, 8)
      .map((entry, index) => ({
        ...entry,
        color: ALLOCATION_COLORS[index % ALLOCATION_COLORS.length],
      }))
  }, [items])

  const lockedListed = useMemo(() => {
    const locked = items.filter((item) => item.locked)
    const listed = items.filter((item) => item.status === 'listed' || Boolean(item.escrow_order_id))
    const lockedValue = locked.reduce((sum, item) => sum + item.value_cents, 0)
    const listedValue = listed.reduce((sum, item) => sum + item.value_cents, 0)
    return { locked, listed, lockedValue, listedValue }
  }, [items])

  const topPositions = useMemo(
    () => [...items].sort((a, b) => b.value_cents - a.value_cents).slice(0, 6),
    [items],
  )
  const externalInflows = me?.external_inflow_cents ?? 0
  const roiBps = me ? derivedRoiBps(me.net_worth_cents, externalInflows) : null

  if (meQuery.isLoading && !me) {
    return (
      <div className="panel-surface p-4">
        <SkeletonRows rows={8} />
      </div>
    )
  }
  if (meQuery.isError && !me) {
    return (
      <ErrorState
        error={meQuery.error}
        title="Portfolio unavailable"
        onRetry={() => void meQuery.refetch()}
      />
    )
  }
  if (!me) {
    return null
  }

  return (
    <div className="space-y-4">
      <section className="relative overflow-hidden rounded-panel border border-line bg-surface shadow-card">
        <div
          aria-hidden
          className="pointer-events-none absolute inset-0"
          style={{
            background:
              'radial-gradient(65% 130% at 4% 0%, rgba(245,196,81,0.16), transparent 58%), radial-gradient(55% 110% at 96% 0%, rgba(57,208,195,0.1), transparent 62%)',
          }}
        />
        <div className="relative grid gap-5 p-4 lg:grid-cols-[minmax(0,1fr)_minmax(0,420px)] lg:items-center lg:p-5">
          <div>
            <p className="micro-label text-gold/80">Net worth</p>
            <p className="num mt-1.5 font-display text-4xl leading-none font-bold tracking-tight text-text">
              {formatUsd(me.net_worth_cents)}
            </p>
            <div className="mt-2 flex flex-wrap items-center gap-1.5">
              <Badge tone={roiBps != null && roiBps >= 0 ? 'profit' : 'loss'}>
                ROI vs external inflows{' '}
                {roiBps != null ? formatPercentBps(roiBps) : '—'}
              </Badge>
              <Badge tone="neutral">
                External inflows {formatUsd(externalInflows)}
              </Badge>
              {me.titles.length > 0 && (
                <Badge tone="gold">{me.titles.length} title{me.titles.length === 1 ? '' : 's'}</Badge>
              )}
            </div>
            <p className="mt-2 max-w-2xl text-[11px] leading-relaxed text-text3">
              Net worth = Market + Vault balances + escrow + inventory FVM + prediction marks −
              debt. External inflows (starting balances, codes, cash rewards) are excluded from
              trading performance and League Score.
            </p>
          </div>
          <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
            <MiniKpi label="Market Balance" value={formatUsd(me.balances.market_cents)} tone="cyan" />
            <MiniKpi label="Vault Balance" value={formatUsd(me.balances.vault_cents)} tone="gold" />
            <MiniKpi label="Inventory FVM" value={formatUsd(inventoryValue || me.inventory_fvm_cents)} />
            <MiniKpi
              label="Liabilities"
              value={formatUsd(me.debt_cents)}
              tone={me.debt_cents > 0 ? 'loss' : 'default'}
            />
          </div>
        </div>
      </section>

      <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-4">
        <KpiCard
          icon={<PieIcon className="size-4" aria-hidden />}
          label="Inventory value (FVM)"
          value={formatUsd(inventoryValue || me.inventory_fvm_cents)}
          caption={`${inventory?.instance_count ?? items.filter((i) => i.kind === 'instance').length} instances · ${inventory?.stack_count ?? items.filter((i) => i.kind === 'stack').length} stacks`}
        />
        <KpiCard
          icon={<TrendingUp className="size-4" aria-hidden />}
          label="Unrealized P&L"
          value={formatSignedUsd(unrealized)}
          tone={unrealized >= 0 ? 'profit' : 'loss'}
          caption="Inventory marks vs cost basis"
        />
        <KpiCard
          icon={<BarChart3 className="size-4" aria-hidden />}
          label="Realized P&L"
          value="—"
          caption="Not exposed by v1 portfolio read API"
        />
        <KpiCard
          icon={<Wallet className="size-4" aria-hidden />}
          label="Prediction positions"
          value={formatUsd(predictionValue)}
          caption={`${positionsQuery.data?.total ?? 0} open position${(positionsQuery.data?.total ?? 0) === 1 ? '' : 's'}`}
        />
      </div>

      <div className="grid gap-4 xl:grid-cols-[minmax(0,1.1fr)_minmax(0,0.9fr)] xl:items-start">
        <div className="space-y-4">
          <Panel
            title="Allocation by category"
            subtitle="Current inventory FVM distribution (no historical net-worth series is stored in v1)"
            icon={<PieIcon className="size-4" aria-hidden />}
            tone="cyan"
          >
            {inventoryQuery.isLoading && !inventory ? (
              <SkeletonRows rows={4} />
            ) : allocation.length === 0 ? (
              <EmptyState
                title="No inventory to allocate yet"
                description="Buy your first skins on the Market or VAULT730 — allocation by category will appear here."
                action={
                  <Link to="/market" className={buttonClasses('market', 'sm')}>
                    Browse Market
                  </Link>
                }
              />
            ) : (
              <DonutChart
                segments={allocation}
                centerLabel="Inventory FVM"
                centerValue={formatUsd(inventoryValue)}
                size={170}
              />
            )}
            <div className="mt-3 grid gap-2 rounded-card border border-line bg-bg/40 p-3 text-[11px] sm:grid-cols-2">
              <BalanceRow label="Market Balance (available)" value={formatUsd(me.balances.market_cents)} />
              <BalanceRow label="Vault Balance (available)" value={formatUsd(me.balances.vault_cents)} />
              <BalanceRow label="Escrow — Market" value={formatUsd(me.escrow.market_cents)} />
              <BalanceRow label="Escrow — Vault" value={formatUsd(me.escrow.vault_cents)} />
              <BalanceRow label="Inventory FVM" value={formatUsd(inventoryValue || me.inventory_fvm_cents)} />
              <BalanceRow label="Prediction marks" value={formatUsd(predictionValue)} />
              <BalanceRow label="Liabilities (credit debt)" value={formatUsd(me.debt_cents)} tone="loss" />
              <BalanceRow label="Net worth" value={formatUsd(me.net_worth_cents)} bold />
            </div>
          </Panel>

          <Panel
            title="Top positions"
            subtitle="Largest inventory holdings by FVM"
            icon={<BarChart3 className="size-4" aria-hidden />}
            action={
              <Link to="/inventory" className="text-[11px] text-cyan hover:underline">
                Full inventory
              </Link>
            }
          >
            {topPositions.length === 0 ? (
              <p className="rounded-card border border-dashed border-line px-3 py-5 text-center text-xs text-text3">
                No inventory positions yet.
              </p>
            ) : (
              <Table>
                <THead>
                  <TR>
                    <TH>Item</TH>
                    <TH className="text-right">Qty</TH>
                    <TH className="text-right">FVM value</TH>
                    <TH className="text-right">Unrealized P/L</TH>
                    <TH>Status</TH>
                  </TR>
                </THead>
                <TBody>
                  {topPositions.map((item) => (
                    <TR key={`${item.kind}:${item.id}`}>
                      <TD>
                        <div className="flex items-center gap-2">
                          <ItemImage
                            image={item.image}
                            alt={item.name}
                            className="size-8 shrink-0 rounded-lg border border-line/60 bg-bg/50"
                          />
                          <div className="min-w-0">
                            <Link
                              to={`/market/${encodeURIComponent(item.sku)}`}
                              className="block max-w-[200px] truncate text-xs font-medium text-text hover:text-cyan"
                            >
                              {item.name}
                            </Link>
                            <span className="text-[10px] text-text3">{item.category_name}</span>
                          </div>
                        </div>
                      </TD>
                      <TD className="num text-right">{formatQty(item.qty)}</TD>
                      <TD className="num text-right font-medium"><Usd cents={item.value_cents} /></TD>
                      <TD
                        className={cn(
                          'num text-right',
                          item.pnl_cents >= 0 ? 'text-profit' : 'text-loss',
                        )}
                      >
                        {formatSignedUsd(item.pnl_cents)}
                      </TD>
                      <TD>
                        <Badge
                          tone={
                            item.status === 'available'
                              ? 'profit'
                              : item.status === 'listed'
                                ? 'warn'
                                : 'neutral'
                          }
                        >
                          {item.status}
                        </Badge>
                      </TD>
                    </TR>
                  ))}
                </TBody>
              </Table>
            )}
          </Panel>

          <Panel
            title="Recent transactions"
            subtitle="Public fills involving your profile"
            icon={<Coins className="size-4" aria-hidden />}
            action={
              <Link to="/news?tab=tape" className="inline-flex items-center gap-1 text-[11px] text-cyan hover:underline">
                Global Tape <ArrowRight className="size-3" aria-hidden />
              </Link>
            }
          >
            {tapeQuery.isLoading && !tapeQuery.data ? (
              <SkeletonRows rows={4} />
            ) : tapeItems.length === 0 ? (
              <p className="rounded-card border border-dashed border-line px-3 py-5 text-center text-xs text-text3">
                No public fills involving your profile yet. Market, VAULT730, Exchange and Lot House
                trades will appear here.
              </p>
            ) : (
              <ul className="space-y-1.5">
                {tapeItems.map((entry) => {
                  const isBuy = entry.buyer_id === me.id
                  const detail = tapeLookup.get(entry.sku)
                  return (
                    <li key={entry.id}>
                      <Link
                        to={`/replay?sku=${encodeURIComponent(entry.sku)}&at=${entry.world_time_ms}`}
                        className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-line bg-bg/35 px-2.5 py-2 text-[11px] transition-colors hover:border-line-strong"
                      >
                        <div className="flex min-w-0 items-center gap-2">
                          <Badge tone={VENUE_TONE[entry.venue] ?? 'neutral'} className="text-[9px]">
                            {VENUE_LABEL[entry.venue] ?? entry.venue.toUpperCase()}
                          </Badge>
                          <span
                            className={cn(
                              'text-[9px] font-semibold uppercase',
                              isBuy ? 'text-cyan' : 'text-gold',
                            )}
                          >
                            {isBuy ? 'Buy' : 'Sell'}
                          </span>
                          <span className="max-w-[190px] truncate text-text2">
                            {detail?.name ?? entry.sku}
                          </span>
                        </div>
                        <div className="num flex items-center gap-2.5 text-[10px] text-text3">
                          <span>
                            {entry.qty} × {formatUsd(entry.unit_price_cents)}
                          </span>
                          <span className="text-text">{formatUsd(entry.gross_cents)}</span>
                          <span>{formatWorldTime(entry.world_time_ms)}</span>
                        </div>
                      </Link>
                    </li>
                  )
                })}
              </ul>
            )}
          </Panel>
        </div>

        <div className="space-y-4">
          <Panel
            title="Credit & Lombard"
            subtitle="Borrow Vault Balance against pledged inventory"
            icon={<CreditCard className="size-4" aria-hidden />}
            tone="gold"
            action={
              <Link
                to="/credit"
                className="inline-flex items-center gap-1 text-[11px] text-gold hover:underline"
              >
                Open Credit <ArrowRight className="size-3" aria-hidden />
              </Link>
            }
          >
            {creditQuery.isLoading && !credit ? (
              <SkeletonRows rows={4} />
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
                    Active loan {credit.loan.id}: payoff {formatUsd(credit.loan.debt_cents)} · LTV{' '}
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
            subtitle="Inventory currently unavailable for sale or use"
            icon={<Lock className="size-4" aria-hidden />}
          >
            <div className="grid grid-cols-2 gap-2 text-[11px]">
              <SmallStat
                label="Locked items"
                value={`${lockedListed.locked.length} · ${formatUsd(lockedListed.lockedValue)}`}
              />
              <SmallStat
                label="Listed / escrowed"
                value={`${lockedListed.listed.length} · ${formatUsd(lockedListed.listedValue)}`}
              />
            </div>
            <p className="mt-2 text-[11px] leading-relaxed text-text3">
              Purchase locks last 30 game minutes; reward, container, trade-up and Armory items use
              a 6h reward lock (scaled by macro trade-hold policies). Listed items sit in escrow
              until their order fills or cancels.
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
      </div>
    </div>
  )
}

function MiniKpi({
  label,
  value,
  tone = 'default',
}: {
  label: string
  value: string
  tone?: 'default' | 'cyan' | 'gold' | 'loss'
}) {
  return (
    <div className="rounded-card border border-line bg-bg/45 px-3 py-2.5">
      <p className="text-[9px] tracking-wide text-text3 uppercase">{label}</p>
      <p
        className={cn(
          'num mt-1 text-sm font-semibold',
          tone === 'cyan'
            ? 'text-cyan'
            : tone === 'gold'
              ? 'text-gold'
              : tone === 'loss'
                ? 'text-loss'
                : 'text-text',
        )}
      >
        {value}
      </p>
    </div>
  )
}

function KpiCard({
  icon,
  label,
  value,
  caption,
  tone = 'default',
}: {
  icon: ReactNode
  label: string
  value: string
  caption: string
  tone?: 'default' | 'profit' | 'loss'
}) {
  return (
    <article className="card-surface p-3.5">
      <div className="flex items-start justify-between gap-2">
        <div>
          <p className="text-[10px] tracking-wide text-text3 uppercase">{label}</p>
          <p
            className={cn(
              'num mt-1 text-lg font-bold',
              tone === 'profit' ? 'text-profit' : tone === 'loss' ? 'text-loss' : 'text-text',
            )}
          >
            {value}
          </p>
        </div>
        <span className="flex size-8 items-center justify-center rounded-[9px] border border-line bg-raised text-text2">
          {icon}
        </span>
      </div>
      <p className="mt-1.5 text-[10px] text-text3">{caption}</p>
    </article>
  )
}

function BalanceRow({
  label,
  value,
  tone,
  bold = false,
}: {
  label: string
  value: string
  tone?: 'loss'
  bold?: boolean
}) {
  return (
    <div className="flex items-center justify-between gap-2">
      <span className="text-text3">{label}</span>
      <span
        className={cn(
          'num',
          bold ? 'font-semibold text-text' : tone === 'loss' && value !== '$0.00' ? 'text-loss' : 'text-text2',
        )}
      >
        {value}
      </span>
    </div>
  )
}

function SmallStat({
  label,
  value,
  tone = 'default',
}: {
  label: string
  value: string
  tone?: 'default' | 'loss'
}) {
  return (
    <div className="rounded-lg border border-line bg-bg/40 px-2.5 py-2">
      <p className="text-[9px] tracking-wide text-text3 uppercase">{label}</p>
      <p className={cn('num mt-0.5 text-xs font-semibold', tone === 'loss' ? 'text-loss' : 'text-text')}>
        {value}
      </p>
    </div>
  )
}

function ShortcutLink({ to, label, hint }: { to: string; label: string; hint: string }) {
  return (
    <Link
      to={to}
      className="flex items-center justify-between gap-2 rounded-card border border-line bg-bg/40 px-3 py-2 text-xs transition-colors hover:border-cyan/40 hover:bg-cyan/[0.04]"
    >
      <span className="min-w-0">
        <span className="block truncate font-display font-semibold text-text">{label}</span>
        <span className="block truncate text-[10px] text-text3">{hint}</span>
      </span>
      <ArrowRight className="size-3.5 shrink-0 text-text3" aria-hidden />
    </Link>
  )
}
