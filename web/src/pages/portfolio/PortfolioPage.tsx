import { Suspense, type ReactNode } from 'react'
import { Link, useSearchParams } from 'react-router-dom'
import {
  BarChart3,
  BookOpen,
  Briefcase,
  CreditCard,
  Crown,
  LayoutDashboard,
  PieChart,
  Swords,
  Trophy,
} from 'lucide-react'

import { useMe } from '../../hooks/queries'
import { useWorldNow } from '../../hooks/useWorldNow'
import { cn } from '../../lib/cn'
import { formatUsd, formatWorldTime, humanizeKey } from '../../lib/format'
import { lazyNamed } from '../../lib/lazyNamed'
import { Avatar } from '../../components/ui/Avatar'
import { Badge } from '../../components/ui/Badge'
import { buttonClasses } from '../../components/ui/buttonClasses'
import { Skeleton } from '../../components/ui/Skeleton'
import { ErrorState } from '../../components/ui/States'
import { CampaignBoomBadges } from '../../components/storefront/CampaignBoomBadges'
import { SectionSkeleton } from '../../components/layout/RouteSkeleton'

const OverviewTab = lazyNamed<Record<string, never>>(
  () => import('../../components/portfolio/OverviewTab'),
  'OverviewTab',
)
const LeaderboardTab = lazyNamed<Record<string, never>>(
  () => import('../../components/portfolio/LeaderboardTab'),
  'LeaderboardTab',
)
const RivalsTab = lazyNamed<Record<string, never>>(
  () => import('../../components/portfolio/RivalsTab'),
  'RivalsTab',
)
const AnalystTab = lazyNamed<Record<string, never>>(
  () => import('../../components/portfolio/AnalystTab'),
  'AnalystTab',
)
const LeagueTab = lazyNamed<Record<string, never>>(
  () => import('../../components/portfolio/LeagueTab'),
  'LeagueTab',
)
const PortfolioJournalTab = lazyNamed<Record<string, never>>(
  () => import('../../components/portfolio/PortfolioJournalTab'),
  'PortfolioJournalTab',
)

type PortfolioTab = 'overview' | 'leaderboard' | 'rivals' | 'analyst' | 'league' | 'journal'

const TABS: Array<{
  id: PortfolioTab
  label: string
  icon: ReactNode
}> = [
  { id: 'overview', label: 'Overview', icon: <LayoutDashboard className="size-3.5" aria-hidden /> },
  { id: 'leaderboard', label: 'Leaderboard', icon: <Crown className="size-3.5" aria-hidden /> },
  { id: 'rivals', label: 'Rivals', icon: <Swords className="size-3.5" aria-hidden /> },
  { id: 'analyst', label: 'Analyst Desk', icon: <BarChart3 className="size-3.5" aria-hidden /> },
  { id: 'league', label: 'League', icon: <Trophy className="size-3.5" aria-hidden /> },
  { id: 'journal', label: 'Journal', icon: <BookOpen className="size-3.5" aria-hidden /> },
]

function parseTab(raw: string | null): PortfolioTab {
  return TABS.some((tab) => tab.id === raw) ? (raw as PortfolioTab) : 'overview'
}

export function PortfolioPage() {
  const [searchParams, setSearchParams] = useSearchParams()
  const tab = parseTab(searchParams.get('tab'))
  const meQuery = useMe(true)
  const worldNow = useWorldNow()
  const me = meQuery.data

  const setTab = (next: PortfolioTab) => {
    const params = new URLSearchParams(searchParams)
    if (next === 'overview') {
      params.delete('tab')
    } else {
      params.set('tab', next)
    }
    setSearchParams(params, { replace: false })
  }

  return (
    <div className="mx-auto max-w-[1520px] space-y-4 px-4 py-4 lg:px-6 lg:py-5">
      <section className="relative overflow-hidden rounded-panel border border-line bg-surface shadow-card">
        <div
          aria-hidden
          className="pointer-events-none absolute inset-0"
          style={{
            background:
              'radial-gradient(60% 120% at 4% 0%, rgba(128,108,245,0.14), transparent 58%), radial-gradient(55% 110% at 96% 0%, rgba(183,167,255,0.11), transparent 62%), linear-gradient(125deg, #221f2c 0%, #16141d 62%, #221f2c 100%)',
          }}
        />
        <div className="relative flex flex-wrap items-start justify-between gap-4 p-4 lg:p-5">
          {meQuery.isLoading && !me ? (
            <div className="flex items-center gap-3">
              <Skeleton className="size-14 rounded-2xl" />
              <div className="space-y-2">
                <Skeleton className="h-5 w-44" />
                <Skeleton className="h-3 w-64" />
              </div>
            </div>
          ) : meQuery.isError && !me ? (
            <ErrorState
              error={meQuery.error}
              title="Profile unavailable"
              onRetry={() => void meQuery.refetch()}
              compact
            />
          ) : me ? (
            <>
              <div className="flex items-start gap-3.5">
                <Avatar
                  initials={me.avatar.initials}
                  color={me.avatar.color}
                  size="lg"
                  label={`${me.name} avatar`}
                />
                <div>
                  <p className="micro-label flex items-center gap-1.5 text-lavender/80">
                    <PieChart className="size-3.5" aria-hidden /> Portfolio &amp; rankings
                  </p>
                  <h1 className="mt-1 flex flex-wrap items-center gap-2 font-display text-xl font-bold tracking-tight text-text sm:text-2xl">
                    {me.name}
                    <Badge tone="lavender-dim">{humanizeKey(me.difficulty)}</Badge>
                  </h1>
                  <p className="num mt-1 text-xs text-text2">
                    Net worth <span className="font-semibold text-lavender">{formatUsd(me.net_worth_cents)}</span>
                    {' · '}World time {formatWorldTime(worldNow)}
                  </p>
                  <CampaignBoomBadges className="mt-2" />
                  {me.titles.length > 0 && (
                    <div className="mt-2 flex flex-wrap gap-1.5">
                      {me.titles.slice(0, 4).map((title) => (
                        <Badge key={title} tone="lavender" className="text-[9px]">
                          {humanizeKey(title)}
                        </Badge>
                      ))}
                      {me.titles.length > 4 && (
                        <span className="num text-[10px] text-text3">+{me.titles.length - 4}</span>
                      )}
                    </div>
                  )}
                </div>
              </div>
              <div className="flex flex-wrap items-center gap-2">
                <Link to="/credit" className={buttonClasses('primary', 'sm')}>
                  <CreditCard className="size-3.5" aria-hidden /> Credit / Lombard
                </Link>
                <Link to="/office" className={buttonClasses('secondary', 'sm')}>
                  <Briefcase className="size-3.5" aria-hidden /> Office
                </Link>
                <Link to="/journal" className={buttonClasses('ghost', 'sm')}>
                  <BookOpen className="size-3.5" aria-hidden /> Journal
                </Link>
              </div>
            </>
          ) : null}
        </div>
      </section>

      <div
        role="tablist"
        aria-label="Portfolio sections"
        className="flex items-center gap-1 overflow-x-auto rounded-panel border border-line bg-surface/70 p-1 scrollbar-none"
      >
        {TABS.map((entry) => {
          const selected = entry.id === tab
          return (
            <button
              key={entry.id}
              type="button"
              role="tab"
              aria-selected={selected}
              onClick={() => setTab(entry.id)}
              className={cn(
                'inline-flex h-9 shrink-0 items-center gap-1.5 rounded-[10px] px-3 font-display text-[13px] font-semibold whitespace-nowrap transition-colors',
                selected
                  ? 'bg-raised2 text-text shadow-sm'
                  : 'text-text3 hover:bg-white/5 hover:text-text2',
              )}
            >
              {entry.icon}
              {entry.label}
            </button>
          )
        })}
      </div>

      <Suspense fallback={<SectionSkeleton label="Loading portfolio section…" />}>
        {tab === 'overview' && <OverviewTab />}
        {tab === 'leaderboard' && <LeaderboardTab />}
        {tab === 'rivals' && <RivalsTab />}
        {tab === 'analyst' && <AnalystTab />}
        {tab === 'league' && <LeagueTab />}
        {tab === 'journal' && <PortfolioJournalTab />}
      </Suspense>
    </div>
  )
}
