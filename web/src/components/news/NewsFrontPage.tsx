import { useMemo } from 'react'

import { useCalendar, useMarketItems, useWorldStatus } from '../../hooks/queries'
import {
  useConsensusAll,
  useNewsList,
  useRegime,
  useSentiment,
} from '../../hooks/newsQueries'
import { useWorldNow } from '../../hooks/useWorldNow'
import { topMovers } from '../../lib/news'
import { MarketPulseHero } from './MarketPulseHero'
import { NewsDailyRecapCard } from './NewsDailyRecapCard'
import { NewsAnalystPanel } from './NewsAnalystPanel'
import { NewsHeadlinesPanel } from './NewsHeadlinesPanel'
import { NewsMoversPanel } from './NewsMoversPanel'
import { NewsRumorsPanel } from './NewsRumorsPanel'
import { NewsUpcomingPanel } from './NewsUpcomingPanel'
import { NewsWhaleWatchPanel } from './NewsWhaleWatchPanel'

export interface NewsFrontPageProps {
  onOpenArticle: (id: string) => void
}

export function NewsFrontPage({ onOpenArticle }: NewsFrontPageProps) {
  const worldNow = useWorldNow()
  const statusQuery = useWorldStatus()
  const regimeQuery = useRegime()
  const newsQuery = useNewsList({ page: 1, per_page: 18 })
  const moversQuery = useMarketItems({ sort: 'top_volume', page: 1, per_page: 100 })
  const sentimentQuery = useSentiment()
  const consensusQuery = useConsensusAll(true)
  const calendarQuery = useCalendar()

  const articles = useMemo(() => newsQuery.data?.items ?? [], [newsQuery.data?.items])
  const movers = useMemo(
    () => topMovers(moversQuery.data?.items ?? [], 5),
    [moversQuery.data?.items],
  )
  const consensusMovers = useMemo(() => {
    const items = [...(consensusQuery.data?.items ?? [])]
    items.sort(
      (a, b) => Math.abs(b.expected_change_bps) - Math.abs(a.expected_change_bps),
    )
    return items.slice(0, 5)
  }, [consensusQuery.data?.items])
  const sentiment = sentimentQuery.data
  const calendar = calendarQuery.data
  const activeEvents = calendar?.active_events ?? []
  const upcoming = useMemo(
    () =>
      [...(calendar?.known_events ?? [])]
        .filter((event) => !event.active && event.starts_at_ms > worldNow)
        .sort((a, b) => a.starts_at_ms - b.starts_at_ms)
        .slice(0, 5),
    [calendar?.known_events, worldNow],
  )
  const rumors = useMemo(
    () => (calendar?.rumors ?? []).filter((rumor) => rumor.status === 'open').slice(0, 4),
    [calendar?.rumors],
  )
  const latestRecap = calendar?.daily_recaps?.at(-1) ?? null
  const whaleAlerts = (regimeQuery.data?.whale_alerts ?? []).slice(0, 4)
  const status = statusQuery.data

  return (
    <div className="space-y-4">
      <MarketPulseHero status={status} regime={regimeQuery.data} />
      <NewsDailyRecapCard recap={latestRecap} />

      <div className="grid gap-4 xl:grid-cols-[minmax(0,1fr)_370px] xl:items-start">
        <div className="min-w-0 space-y-4">
          <NewsMoversPanel
            loading={moversQuery.isLoading && !moversQuery.data}
            gainers={movers.gainers}
            losers={movers.losers}
          />

          <NewsHeadlinesPanel
            articles={articles}
            loading={newsQuery.isLoading && !newsQuery.data}
            hasData={Boolean(newsQuery.data)}
            total={newsQuery.data?.total ?? 0}
            onOpenArticle={onOpenArticle}
          />

          <NewsWhaleWatchPanel alerts={whaleAlerts} />
        </div>

        <div className="min-w-0 space-y-4">
          <NewsAnalystPanel
            loading={sentimentQuery.isLoading && !sentiment}
            sentiment={sentiment}
            consensusMovers={consensusMovers}
          />
          <NewsUpcomingPanel
            loading={calendarQuery.isLoading && !calendar}
            activeEvents={activeEvents}
            upcoming={upcoming}
            worldNow={worldNow}
          />
          <NewsRumorsPanel rumors={rumors} />
        </div>
      </div>
    </div>
  )
}
