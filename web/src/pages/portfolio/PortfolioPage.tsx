import { Suspense, type ReactNode } from 'react'
import { useSearchParams } from 'react-router-dom'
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
import { formatUsd, formatWorldTime, humanizeKey } from '../../lib/format'
import { lazyNamed } from '../../lib/lazyNamed'
import { Badge } from '../../components/ui/Badge'
import { ButtonLink } from '../../components/ui/ButtonLink'
import { SegmentedControl } from '../../components/ui/Tabs'
import { ErrorState } from '../../components/ui/States'
import { Skeleton } from '../../components/ui/Skeleton'
import { CampaignBoomBadges } from '../../components/storefront/CampaignBoomBadges'
import { SectionSkeleton } from '../../components/layout/RouteSkeleton'
import { PageHeader } from '../../components/layout/PageHeader'
import { PageShell } from '../../components/layout/PageShell'

const OverviewTab = lazyNamed<{ worldTimeMs: number }>(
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
    <PageShell width="reading">
      <PageHeader
        hero
        icon={<PieChart className="size-5" aria-hidden />}
        eyebrow="Portfolio & rankings"
        title={me?.name ?? 'Portfolio'}
        badges={
          me ? (
            <>
              <Badge tone="info">{humanizeKey(me.difficulty)}</Badge>
            </>
          ) : undefined
        }
        subtitle={
          me ? (
            <>
              Net worth{' '}
              <span className="num font-semibold text-lavender">
                {formatUsd(me.net_worth_cents)}
              </span>{' '}
              · World time {formatWorldTime(worldNow)}
            </>
          ) : undefined
        }
        actions={
          me ? (
            <>
              <ButtonLink
                to="/credit"
                variant="primary"
                size="sm"
                leftIcon={<CreditCard className="size-3.5" aria-hidden />}
              >
                Credit / Lombard
              </ButtonLink>
              <ButtonLink
                to="/office"
                variant="secondary"
                size="sm"
                leftIcon={<Briefcase className="size-3.5" aria-hidden />}
              >
                Office
              </ButtonLink>
              <ButtonLink
                to="/journal"
                variant="ghost"
                size="sm"
                leftIcon={<BookOpen className="size-3.5" aria-hidden />}
              >
                Journal
              </ButtonLink>
            </>
          ) : undefined
        }
      >
        {meQuery.isLoading && !me ? (
          <div className="flex items-center gap-3">
            <Skeleton className="size-14 rounded-panel" />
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
          <div className="space-y-2">
            <CampaignBoomBadges />
            {me.titles.length > 0 && (
              <div className="flex flex-wrap gap-1.5">
                {me.titles.slice(0, 4).map((title) => (
                  <Badge key={title} tone="lavender" className="text-micro">
                    {humanizeKey(title)}
                  </Badge>
                ))}
                {me.titles.length > 4 && (
                  <span className="num text-micro text-text3">+{me.titles.length - 4}</span>
                )}
              </div>
            )}
          </div>
        ) : null}
      </PageHeader>

      <SegmentedControl
        ariaLabel="Portfolio sections"
        value={tab}
        onChange={setTab}
        items={TABS.map((entry) => ({ id: entry.id, label: <>{entry.icon}{entry.label}</> }))}
      />

      <Suspense fallback={<SectionSkeleton label="Loading portfolio section…" />}>
        {tab === 'overview' && <OverviewTab worldTimeMs={worldNow} />}
        {tab === 'leaderboard' && <LeaderboardTab />}
        {tab === 'rivals' && <RivalsTab />}
        {tab === 'analyst' && <AnalystTab />}
        {tab === 'league' && <LeagueTab />}
        {tab === 'journal' && <PortfolioJournalTab />}
      </Suspense>
    </PageShell>
  )
}
