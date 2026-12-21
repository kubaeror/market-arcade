import type { ReactNode } from 'react'
import { Link } from 'react-router-dom'
import {
  ArrowLeft,
  ArrowRight,
  Award,
  BarChart3,
  BookOpen,
  Building2,
  CalendarClock,
  Eye,
  FileText,
  Flame,
  Newspaper,
  Shield,
  Skull,
  TrendingUp,
} from 'lucide-react'

import type { GazetteIssue } from '../../api/types'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { cn } from '../../lib/cn'
import {
  formatIndexMicros,
  formatPercentBps,
  formatQty,
  formatSignedUsd,
  formatUsd,
  formatWorldTime,
  humanizeKey,
} from '../../lib/format'
import { newsCategoryLabel, newsCategoryTone, VENUE_LABEL, VENUE_TONE } from '../../lib/news'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { ItemImage } from '../ui/ItemImage'
import { Table, TBody, TD, TH, THead, TR } from '../ui/Table'
import { ChangeBadge } from '../ui/Usd'

function SectionTitle({
  icon,
  title,
  subtitle,
}: {
  icon: ReactNode
  title: string
  subtitle?: string
}) {
  return (
    <div className="mb-2.5 flex items-center gap-2 border-b border-line pb-2">
      <span className="flex size-7 items-center justify-center rounded-lg border border-line bg-raised text-gold">
        {icon}
      </span>
      <div>
        <h2 className="font-display text-sm font-semibold tracking-tight text-text">{title}</h2>
        {subtitle && <p className="text-[10px] text-text3">{subtitle}</p>}
      </div>
    </div>
  )
}

function EmptyNote({ text }: { text: string }) {
  return <p className="rounded-lg border border-dashed border-line px-3 py-3 text-[11px] text-text3">{text}</p>
}

export function GazetteReader({
  issue,
  onBack,
  onOpenArticle,
}: {
  issue: GazetteIssue
  onBack: () => void
  onOpenArticle: (id: string) => void
}) {
  const skus = [
    issue.cover_sku,
    ...issue.featured_items,
    ...issue.top_headlines.flatMap((article) => article.related_skus),
  ].filter((sku): sku is string => Boolean(sku))
  const lookup = useSkuLookup([...new Set(skus)])
  const cover = issue.cover_sku ? lookup.get(issue.cover_sku) : undefined
  const index = issue.index_summary
  const published = issue.published_at_ms > 0

  return (
    <article className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <Button
          variant="secondary"
          size="sm"
          onClick={onBack}
          leftIcon={<ArrowLeft className="size-3.5" />}
        >
          All issues
        </Button>
        <div className="flex flex-wrap items-center gap-1.5">
          <Badge tone="gold">Issue #{issue.issue_number}</Badge>
          <Badge tone={published ? 'profit' : 'warn'}>
            {published ? `Published ${formatWorldTime(issue.published_at_ms)}` : 'Current week preview (unpublished)'}
          </Badge>
        </div>
      </div>

      <section className="relative overflow-hidden rounded-panel border border-line bg-[#0f1318] shadow-card">
        <div
          aria-hidden
          className="pointer-events-none absolute inset-0 opacity-80"
          style={{
            background:
              'radial-gradient(70% 130% at 8% 0%, rgba(245,196,81,0.16), transparent 58%), radial-gradient(50% 100% at 95% 0%, rgba(57,208,195,0.1), transparent 62%)',
          }}
        />
        <div className="relative grid gap-5 p-5 lg:grid-cols-[minmax(0,1fr)_280px] lg:items-center lg:p-7">
          <div>
            <p className="border-b border-white/15 pb-2 font-display text-xs tracking-[0.4em] text-text3 uppercase">
              {issue.title || 'The Vault Gazette'}
            </p>
            <p className="mt-3 flex flex-wrap items-center gap-2 text-[11px] text-text3">
              <span>Issue #{issue.issue_number}</span>
              <span>·</span>
              <span className="num">
                {formatWorldTime(issue.week_start_ms)} — {formatWorldTime(issue.week_end_ms)}
              </span>
            </p>
            <h1 className="mt-3 font-display text-2xl leading-tight font-bold tracking-tight text-text sm:text-3xl">
              {issue.cover_headline}
            </h1>
            <p className="mt-2 max-w-2xl font-display text-sm leading-relaxed text-text2">
              {issue.cover_lead}
            </p>
            {issue.cover_body && (
              <p className="mt-2 max-w-2xl text-xs leading-relaxed text-text3">{issue.cover_body}</p>
            )}
            {issue.featured_items.length > 0 && (
              <div className="mt-3 flex flex-wrap gap-1.5">
                {issue.featured_items.map((sku) => (
                  <Link
                    key={sku}
                    to={`/market/${encodeURIComponent(sku)}`}
                    className="inline-flex items-center gap-1 rounded-full border border-gold/25 bg-gold/[0.06] px-2 py-0.5 text-[10px] text-gold hover:border-gold/50"
                  >
                    {lookup.get(sku)?.name ?? sku}
                    <ArrowRight className="size-2.5" aria-hidden />
                  </Link>
                ))}
              </div>
            )}
          </div>
          <div className="flex flex-col items-center gap-3">
            {cover && (
              <div className="flex w-full items-center gap-3 rounded-card border border-gold/25 bg-bg/50 p-3">
                <ItemImage
                  image={cover.image}
                  alt={cover.name}
                  className="size-20 shrink-0 rounded-lg"
                />
                <div className="min-w-0">
                  <p className="micro-label text-gold/80">Cover item</p>
                  <Link
                    to={`/market/${encodeURIComponent(cover.sku)}`}
                    className="mt-0.5 block truncate font-display text-xs font-semibold text-text hover:text-gold"
                  >
                    {cover.name}
                  </Link>
                  <p className="num mt-1 text-[11px] text-text2">
                    {formatUsd(cover.reference_price_cents)} ref
                  </p>
                </div>
              </div>
            )}
            <div className="grid w-full grid-cols-2 gap-2">
              <IndexStat label="V730 Index" value={index ? formatIndexMicros(index.index_value_micros) : '—'} />
              <div className="rounded-card border border-line bg-bg/45 px-2.5 py-2">
                <p className="text-[9px] tracking-wide text-text3 uppercase">Change</p>
                <div className="mt-0.5 flex flex-wrap items-center gap-1.5 text-[11px]">
                  <span className="text-text3">24h</span>
                  <ChangeBadge bps={index?.change_24h_bps} compact />
                  <span className="text-text3">7D</span>
                  <ChangeBadge bps={index?.change_7d_bps} compact />
                </div>
              </div>
              <IndexStat
                label="Breadth"
                value={index ? formatPercentBps(index.breadth_bps, { signed: false, decimals: 1 }) : '—'}
              />
              <IndexStat label="Volume" value={index ? formatUsd(index.volume_gross_cents) : '—'} />
            </div>
            <Badge tone="gold" className="capitalize">
              {humanizeKey(index?.regime || 'calm')} regime
            </Badge>
          </div>
        </div>
      </section>

      <div className="grid gap-4 xl:grid-cols-2 xl:items-start">
        <section className="panel-surface p-4">
          <SectionTitle
            icon={<Newspaper className="size-3.5" aria-hidden />}
            title="Top stories"
            subtitle={`${issue.top_headlines.length} stories from the week`}
          />
          {issue.top_headlines.length === 0 ? (
            <EmptyNote text="No front-page stories were filed this week." />
          ) : (
            <ul className="space-y-2">
              {issue.top_headlines.map((article) => (
                <li key={article.id}>
                  <button
                    type="button"
                    onClick={() => onOpenArticle(article.id)}
                    className="w-full rounded-card border border-line bg-bg/35 px-3 py-2.5 text-left transition-colors hover:border-line-strong hover:bg-white/[0.03]"
                  >
                    <div className="flex flex-wrap items-center gap-1.5">
                      <Badge tone={newsCategoryTone(article.category)}>
                        {newsCategoryLabel(article.category)}
                      </Badge>
                      {article.is_rumor && <Badge tone="warn">Rumour</Badge>}
                      <span className="num text-[10px] text-text3">
                        {formatWorldTime(article.world_time_ms)}
                      </span>
                    </div>
                    <p className="mt-1 font-display text-xs font-semibold leading-snug text-text">
                      {article.headline}
                    </p>
                    <p className="mt-0.5 line-clamp-2 text-[11px] leading-relaxed text-text2">
                      {article.lead}
                    </p>
                  </button>
                </li>
              ))}
            </ul>
          )}
        </section>

        <section className="panel-surface p-4">
          <SectionTitle
            icon={<BookOpen className="size-3.5" aria-hidden />}
            title="Market wrap"
            subtitle="Index, top prints and top flips"
          />
          <div className="mb-3 rounded-card border border-line bg-bg/40 p-3 text-[11px] leading-relaxed text-text2">
            The V730 index closed the week at{' '}
            <span className="num font-semibold text-text">
              {index ? formatIndexMicros(index.index_value_micros) : '—'}
            </span>{' '}
            in a <span className="text-gold">{humanizeKey(index?.regime || 'calm')}</span> regime,
            breadth {index ? formatPercentBps(index.breadth_bps, { signed: false, decimals: 1 }) : '—'} and{' '}
            <span className="num">{index ? formatUsd(index.volume_gross_cents) : '—'}</span> gross
            volume across the tape.
          </div>
          <h3 className="mb-1.5 text-[10px] font-semibold tracking-wide text-text3 uppercase">
            Top prints
          </h3>
          {issue.top_prints.length === 0 ? (
            <EmptyNote text="No standout prints this week." />
          ) : (
            <Table>
              <THead>
                <TR>
                  <TH>Item</TH>
                  <TH>Venue</TH>
                  <TH className="text-right">Qty</TH>
                  <TH className="text-right">Price</TH>
                  <TH className="text-right">Value</TH>
                  <TH>Buyer → Seller</TH>
                </TR>
              </THead>
              <TBody>
                {issue.top_prints.slice(0, 10).map((row) => (
                  <TR key={row.tape_id}>
                    <TD>
                      <Link
                        to={`/market/${encodeURIComponent(row.sku)}`}
                        className="block max-w-[160px] truncate text-[11px] font-medium text-text hover:text-cyan"
                      >
                        {row.item_name || row.sku}
                      </Link>
                      <span className="num block text-[9px] text-text3">{formatWorldTime(row.world_time_ms)}</span>
                    </TD>
                    <TD>
                      <Badge tone={VENUE_TONE[row.venue] ?? 'neutral'} className="text-[9px]">
                        {VENUE_LABEL[row.venue] ?? row.venue.toUpperCase()}
                      </Badge>
                    </TD>
                    <TD className="num text-right">{formatQty(row.qty)}</TD>
                    <TD className="num text-right">{formatUsd(row.unit_price_cents)}</TD>
                    <TD className="num text-right font-medium text-text">{formatUsd(row.gross_cents)}</TD>
                    <TD className="num max-w-[150px] truncate text-[10px] text-text3">
                      {row.buyer} → {row.seller}
                    </TD>
                  </TR>
                ))}
              </TBody>
            </Table>
          )}
          <h3 className="mt-4 mb-1.5 text-[10px] font-semibold tracking-wide text-text3 uppercase">
            Top flips
          </h3>
          {issue.top_flips.length === 0 ? (
            <EmptyNote text="No public flips were tracked this week." />
          ) : (
            <Table>
              <THead>
                <TR>
                  <TH>Handle</TH>
                  <TH>Item</TH>
                  <TH className="text-right">Qty</TH>
                  <TH className="text-right">Buy</TH>
                  <TH className="text-right">Sell</TH>
                  <TH className="text-right">Profit</TH>
                </TR>
              </THead>
              <TBody>
                {issue.top_flips.slice(0, 10).map((row, index_) => (
                  <TR key={`${row.handle}-${row.sku}-${index_}`}>
                    <TD className="num text-[11px] text-text2">{row.handle}</TD>
                    <TD className="max-w-[160px] truncate text-[11px]">{row.item_name || row.sku}</TD>
                    <TD className="num text-right">{formatQty(row.qty)}</TD>
                    <TD className="num text-right">{formatUsd(row.buy_price_cents)}</TD>
                    <TD className="num text-right">{formatUsd(row.sell_price_cents)}</TD>
                    <TD
                      className={cn(
                        'num text-right font-medium',
                        row.profit_cents >= 0 ? 'text-profit' : 'text-loss',
                      )}
                    >
                      {formatSignedUsd(row.profit_cents)}
                    </TD>
                  </TR>
                ))}
              </TBody>
            </Table>
          )}
        </section>

        <section className="panel-surface p-4">
          <SectionTitle
            icon={<Award className="size-3.5" aria-hidden />}
            title="League tables"
            subtitle="Weekly division standings at publication"
          />
          {issue.league_tables.length === 0 ? (
            <EmptyNote text="No league tables were published for this week." />
          ) : (
            <div className="space-y-3">
              {issue.league_tables.map((table) => (
                <div key={table.division_id} className="rounded-card border border-line bg-bg/35 p-2.5">
                  <p className="mb-1.5 font-display text-xs font-semibold text-gold">
                    {table.division_name}
                  </p>
                  <Table>
                    <THead>
                      <TR>
                        <TH>#</TH>
                        <TH>Trader</TH>
                        <TH>Status</TH>
                        <TH className="text-right">Score</TH>
                        <TH className="text-right">ΔNetWorth</TH>
                        <TH>Note</TH>
                      </TR>
                    </THead>
                    <TBody>
                      {table.rows.slice(0, 12).map((row) => (
                        <TR key={row.participant_id}>
                          <TD className="num">{row.rank}</TD>
                          <TD className="max-w-[140px] truncate font-medium text-text">{row.name}</TD>
                          <TD>
                            <Badge tone={row.status === 'inactive' ? 'neutral' : 'profit'}>
                              {humanizeKey(row.status)}
                            </Badge>
                          </TD>
                          <TD className="num text-right">{formatUsd(row.score_cents)}</TD>
                          <TD className="num text-right">
                            {formatSignedUsd(row.delta_net_worth_cents)}
                          </TD>
                          <TD className="max-w-[140px] truncate text-[10px] text-text3">
                            {row.status_note || '—'}
                          </TD>
                        </TR>
                      ))}
                    </TBody>
                  </Table>
                </div>
              ))}
            </div>
          )}
        </section>

        <section className="panel-surface p-4">
          <SectionTitle
            icon={<Skull className="size-3.5" aria-hidden />}
            title="Obituaries"
            subtitle="Firms that closed their doors"
          />
          {issue.obituaries.length === 0 ? (
            <EmptyNote text="No firms were declared bankrupt this week." />
          ) : (
            <ul className="space-y-2">
              {issue.obituaries.map((row) => (
                <li key={row.id} className="rounded-card border border-loss/20 bg-loss/[0.04] px-3 py-2.5 text-xs">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <p className="font-display font-semibold text-text">{row.firm_name}</p>
                    <span className="num text-[10px] text-text3">{formatWorldTime(row.closed_at_ms)}</span>
                  </div>
                  <p className="mt-0.5 text-[11px] text-text3">
                    {row.archetype} · lots pending {row.lots_pending}
                  </p>
                  {row.note && <p className="mt-1 text-[11px] leading-relaxed text-text2">{row.note}</p>}
                </li>
              ))}
            </ul>
          )}
        </section>

        <section className="panel-surface p-4">
          <SectionTitle
            icon={<Shield className="size-3.5" aria-hidden />}
            title="Armory Review"
            subtitle={`Rotation #${issue.armory_review.rotation_index}`}
          />
          <p className="font-display text-xs font-semibold text-text">
            {issue.armory_review.theme || 'Standard rotation'}
          </p>
          <div className="mt-2 grid grid-cols-3 gap-2 text-[11px]">
            <MiniStat label="Passes bought" value={formatQty(issue.armory_review.passes_bought_total)} />
            <MiniStat label="Redemptions" value={formatQty(issue.armory_review.redemptions_total)} />
            <MiniStat label="Credits spent" value={formatQty(issue.armory_review.credits_spent_total)} />
          </div>
          <p className="mt-2 text-[11px] leading-relaxed text-text2">
            {issue.armory_review.summary || 'No Armory summary was recorded for this rotation.'}
          </p>
        </section>

        <section className="panel-surface p-4">
          <SectionTitle
            icon={<FileText className="size-3.5" aria-hidden />}
            title="Rumour Verdict"
            subtitle="Which whispers were confirmed or denied"
          />
          {issue.rumor_verdicts.length === 0 ? (
            <EmptyNote text="No rumours reached a verdict this week." />
          ) : (
            <ul className="space-y-2">
              {issue.rumor_verdicts.map((row) => (
                <li key={row.rumor_id} className="rounded-card border border-line bg-bg/35 px-3 py-2.5 text-xs">
                  <div className="flex flex-wrap items-center gap-1.5">
                    <Badge
                      tone={
                        row.verdict.toLowerCase().includes('confirm')
                          ? 'profit'
                          : row.verdict.toLowerCase().includes('den')
                            ? 'loss'
                            : 'warn'
                      }
                    >
                      {humanizeKey(row.verdict)}
                    </Badge>
                    <Badge tone="outline">{humanizeKey(row.topic)}</Badge>
                    <Badge tone="neutral">{humanizeKey(row.credibility)} credibility</Badge>
                  </div>
                  <p className="mt-1 font-medium text-text">{row.headline}</p>
                  {row.resolved_at_ms != null && (
                    <p className="num mt-0.5 text-[10px] text-text3">
                      Resolved {formatWorldTime(row.resolved_at_ms)}
                    </p>
                  )}
                </li>
              ))}
            </ul>
          )}
        </section>

        <section className="panel-surface p-4">
          <SectionTitle
            icon={<BarChart3 className="size-3.5" aria-hidden />}
            title="Analyst Desk"
            subtitle={`${issue.analyst_desk.sample_size} analyst views · median change ${formatPercentBps(issue.analyst_desk.median_change_bps)}`}
          />
          <p className="text-[11px] leading-relaxed text-text2">
            {issue.analyst_desk.summary || 'Analysts saw no decisive skew across tracked names this week.'}
          </p>
          <div className="mt-2 space-y-1.5 text-[11px]">
            <div>
              <p className="mb-1 flex items-center gap-1 text-[10px] text-profit uppercase">
                <TrendingUp className="size-3" aria-hidden /> Bullish symbols
              </p>
              <div className="flex flex-wrap gap-1.5">
                {issue.analyst_desk.bullish_symbols.length === 0 ? (
                  <span className="text-text3">None</span>
                ) : (
                  issue.analyst_desk.bullish_symbols.map((symbol) => (
                    <Link
                      key={symbol}
                      to={`/market/${encodeURIComponent(symbol)}`}
                      className="rounded-full border border-profit/25 bg-profit/[0.06] px-2 py-0.5 text-[10px] text-profit hover:border-profit/50"
                    >
                      {symbol}
                    </Link>
                  ))
                )}
              </div>
            </div>
            <div>
              <p className="mb-1 flex items-center gap-1 text-[10px] text-loss uppercase">
                <TrendingUp className="size-3 rotate-180" aria-hidden /> Bearish symbols
              </p>
              <div className="flex flex-wrap gap-1.5">
                {issue.analyst_desk.bearish_symbols.length === 0 ? (
                  <span className="text-text3">None</span>
                ) : (
                  issue.analyst_desk.bearish_symbols.map((symbol) => (
                    <Link
                      key={symbol}
                      to={`/market/${encodeURIComponent(symbol)}`}
                      className="rounded-full border border-loss/25 bg-loss/[0.06] px-2 py-0.5 text-[10px] text-loss hover:border-loss/50"
                    >
                      {symbol}
                    </Link>
                  ))
                )}
              </div>
            </div>
          </div>
        </section>

        <section className="panel-surface p-4">
          <SectionTitle
            icon={<Eye className="size-3.5" aria-hidden />}
            title="Rival Watch"
            subtitle="Public duels, shared SKUs and challenge records"
          />
          {issue.rival_watch.length === 0 ? (
            <EmptyNote text="No rival duels had public results this week." />
          ) : (
            <Table>
              <THead>
                <TR>
                  <TH>Rival</TH>
                  <TH>Rivalry</TH>
                  <TH className="text-right">Shared SKUs</TH>
                  <TH className="text-right">Challenges</TH>
                  <TH className="text-right">Won</TH>
                </TR>
              </THead>
              <TBody>
                {issue.rival_watch.map((row) => (
                  <TR key={`${row.profile_id}-${row.rival_id}`}>
                    <TD className="text-[11px] font-medium text-text">{row.rival_name}</TD>
                    <TD>
                      <Badge tone="cyan">{row.rivalry_label}</Badge>
                    </TD>
                    <TD className="num text-right">{row.shared_skus}</TD>
                    <TD className="num text-right">{row.challenges_played}</TD>
                    <TD className="num text-right text-profit">{row.challenges_won}</TD>
                  </TR>
                ))}
              </TBody>
            </Table>
          )}
        </section>

        <section className="panel-surface p-4">
          <SectionTitle
            icon={<Building2 className="size-3.5" aria-hidden />}
            title="Firm Reports"
            subtitle="Weekly notes filed by bot firms"
          />
          {issue.firm_reports.length === 0 ? (
            <EmptyNote text="No firm reports were filed this week." />
          ) : (
            <ul className="space-y-2">
              {issue.firm_reports.map((report) => (
                <li key={report.firm_id} className="rounded-card border border-line bg-bg/35 px-3 py-2.5 text-xs">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <p className="font-display font-semibold text-text">{report.firm_name}</p>
                    <span className="num text-[10px] text-text3">
                      NW {formatSignedUsd(report.net_worth_change_cents)} · realized{' '}
                      {formatSignedUsd(report.realized_pnl_cents)} · unrealized{' '}
                      {formatSignedUsd(report.unrealized_pnl_cents)}
                    </span>
                  </div>
                  <p className="mt-0.5 text-[11px] font-medium text-text2">{report.title}</p>
                  <p className="mt-1 text-[11px] leading-relaxed text-text2">{report.body}</p>
                  {report.top_positions.length > 0 && (
                    <div className="mt-1.5 flex flex-wrap gap-1.5">
                      {report.top_positions.slice(0, 5).map((sku) => (
                        <Badge key={sku} tone="outline" mono>
                          {sku}
                        </Badge>
                      ))}
                    </div>
                  )}
                  {report.outlook && (
                    <p className="mt-1 text-[11px] text-text3">
                      <span className="font-medium text-text2">Outlook:</span> {report.outlook}
                    </p>
                  )}
                </li>
              ))}
            </ul>
          )}
        </section>

        {issue.quiet_leaks.length > 0 && (
          <section className="panel-surface p-4">
            <SectionTitle
              icon={<Flame className="size-3.5" aria-hidden />}
              title="Quiet Desk leaks"
              subtitle="Only publicly leaked items — private Quiet Ledger is never shown"
            />
            <ul className="space-y-2">
              {issue.quiet_leaks.map((leak, index) => (
                <li
                  key={`${leak.sku}-${leak.at_ms}-${index}`}
                  className="rounded-card border border-warn/20 bg-warn/[0.04] px-3 py-2 text-xs"
                >
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <Badge tone="warn">{humanizeKey(leak.tier)}</Badge>
                      <span className="num text-[10px] text-text3">
                        {leak.qty} × {leak.sku} · {formatUsd(leak.value_cents)}
                      </span>
                    </div>
                    <span className="num text-[10px] text-text3">{formatWorldTime(leak.at_ms)}</span>
                  </div>
                  <p className="mt-1 text-[11px] text-text2">{leak.headline}</p>
                </li>
              ))}
            </ul>
          </section>
        )}

        <section className="panel-surface p-4">
          <SectionTitle
            icon={<CalendarClock className="size-3.5" aria-hidden />}
            title="Upcoming"
            subtitle="What to watch next week"
          />
          {issue.upcoming.length === 0 ? (
            <EmptyNote text="No calendar entries were scheduled at publication." />
          ) : (
            <ul className="space-y-1.5">
              {issue.upcoming.slice(0, 8).map((event) => (
                <li
                  key={event.template_id}
                  className="flex items-center justify-between gap-2 rounded-lg border border-line bg-bg/40 px-2.5 py-1.5 text-[11px]"
                >
                  <span className="min-w-0">
                    <span className="block truncate font-medium text-text">{event.name}</span>
                    <span className="text-[10px] text-text3">{event.description}</span>
                  </span>
                  <span className="num shrink-0 text-[10px] text-text3">
                    {event.starts_at_ms > 0 ? formatWorldTime(event.starts_at_ms) : humanizeKey(event.kind)}
                  </span>
                </li>
              ))}
            </ul>
          )}
        </section>
      </div>
    </article>
  )
}

function IndexStat({ label, value }: { label: string; value: string }) {
  return (
    <div className="rounded-card border border-line bg-bg/45 px-2.5 py-2">
      <p className="text-[9px] tracking-wide text-text3 uppercase">{label}</p>
      <p className="num mt-0.5 text-xs font-semibold text-text">{value}</p>
    </div>
  )
}

function MiniStat({ label, value }: { label: string; value: string }) {
  return (
    <div className="rounded-lg border border-line bg-bg/40 px-2.5 py-2">
      <p className="text-[9px] tracking-wide text-text3 uppercase">{label}</p>
      <p className="num mt-0.5 text-xs font-semibold text-text">{value}</p>
    </div>
  )
}
