import { Suspense, type ReactNode } from 'react'
import { Link, useSearchParams } from 'react-router-dom'
import { BookOpen, CalendarClock, Flame, Newspaper, Radio, Rss } from 'lucide-react'

import type { NewsTab } from '../../lib/news'
import { NEWS_TABS, parseNewsTab } from '../../lib/news'
import type { GazetteTabProps } from '../../components/news/GazetteTab'
import type { NewsFrontPageProps } from '../../components/news/NewsFrontPage'
import { NewsArticleModal } from '../../components/news/NewsArticleModal'
import { lazyNamed } from '../../lib/lazyNamed'
import { SectionSkeleton } from '../../components/layout/RouteSkeleton'
import { CampaignBoomBadges } from '../../components/storefront/CampaignBoomBadges'
import { Tabs } from '../../components/ui/Tabs'

const NewsFrontPage = lazyNamed<NewsFrontPageProps>(
  () => import('../../components/news/NewsFrontPage'),
  'NewsFrontPage',
)
const TapeTab = lazyNamed<Record<string, never>>(
  () => import('../../components/news/TapeTab'),
  'TapeTab',
)
const GazetteTab = lazyNamed<GazetteTabProps>(
  () => import('../../components/news/GazetteTab'),
  'GazetteTab',
)
const WiresTab = lazyNamed<Record<string, never>>(
  () => import('../../components/news/WiresTab'),
  'WiresTab',
)
const CalendarTab = lazyNamed<Record<string, never>>(
  () => import('../../components/news/CalendarTab'),
  'CalendarTab',
)

const TAB_ICONS: Record<NewsTab, ReactNode> = {
  front: <Newspaper className="size-3.5" aria-hidden />,
  tape: <Radio className="size-3.5" aria-hidden />,
  gazette: <BookOpen className="size-3.5" aria-hidden />,
  wires: <Rss className="size-3.5" aria-hidden />,
  calendar: <CalendarClock className="size-3.5" aria-hidden />,
}

export function NewsroomPage() {
  const [searchParams, setSearchParams] = useSearchParams()
  const tab = parseNewsTab(searchParams.get('tab'))
  const articleParam = searchParams.get('article')
  const issueRaw = searchParams.get('issue')
  const issueNumber = issueRaw && /^\d+$/.test(issueRaw) && Number(issueRaw) > 0 ? Number(issueRaw) : null

  const setTab = (next: NewsTab) => {
    const params = new URLSearchParams(searchParams)
    if (next === 'front') {
      params.delete('tab')
    } else {
      params.set('tab', next)
    }
    params.delete('article')
    if (next !== 'gazette') {
      params.delete('issue')
    }
    setSearchParams(params, { replace: false })
  }

  const openArticle = (id: string) => {
    const params = new URLSearchParams(searchParams)
    params.set('article', id)
    setSearchParams(params, { replace: false })
  }

  const closeArticle = () => {
    const params = new URLSearchParams(searchParams)
    params.delete('article')
    setSearchParams(params, { replace: true })
  }

  const selectIssue = (issue: number | null) => {
    const params = new URLSearchParams(searchParams)
    params.delete('article')
    params.set('tab', 'gazette')
    if (issue == null) {
      params.delete('issue')
    } else {
      params.set('issue', String(issue))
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
              'radial-gradient(60% 120% at 4% 0%, rgba(128,108,245,0.13), transparent 58%), radial-gradient(55% 110% at 96% 0%, rgba(183,167,255,0.11), transparent 62%), linear-gradient(125deg, #221f2c 0%, #16141d 62%, #221f2c 100%)',
          }}
        />
        <div className="relative flex flex-wrap items-center justify-between gap-3 p-4 lg:p-5">
          <div className="flex items-start gap-3.5">
            <span className="flex size-11 shrink-0 items-center justify-center rounded-2xl border border-lavender-dim/35 bg-lavender-dim/10 text-lavender-dim shadow-[0_0_28px_-10px_rgba(183,167,255,0.8)]">
              <Newspaper className="size-5" aria-hidden />
            </span>
            <div>
              <p className="micro-label text-lavender-dim/80">Newsroom · Tape · Gazette · Wires</p>
              <h1 className="mt-1 font-display text-xl font-bold tracking-tight text-text sm:text-2xl">
                The market writes its own news.
              </h1>
              <p className="mt-1 max-w-3xl text-xs leading-relaxed text-text2">
                Market Pulse and top movers, editorial headlines generated from real world data,
                the live Global Tape, four wire feeds, weekly Vault Gazette issues and the world
                calendar with rumours and countdowns.
              </p>
              <CampaignBoomBadges className="mt-2.5" />
              <Link
                to="/sticker-boom"
                className="mt-2 inline-flex items-center gap-1 text-[11px] font-semibold text-warn hover:underline"
              >
                <Flame className="size-3.5" aria-hidden /> Open the Sticker Boom hub
              </Link>
            </div>
          </div>
        </div>
      </section>

      <div className="flex flex-wrap items-center justify-between gap-2">
        <Tabs
          ariaLabel="Newsroom sections"
          value={tab}
          onChange={setTab}
          items={NEWS_TABS.map((entry) => ({
            id: entry.id,
            label: (
              <span className="inline-flex items-center gap-1.5">
                {TAB_ICONS[entry.id]} {entry.label}
              </span>
            ),
          }))}
        />
        <p className="hidden text-[11px] text-text3 sm:block">
          Ticker links deep-link straight into Tape and Calendar tabs.
        </p>
      </div>

      <Suspense fallback={<SectionSkeleton label="Loading newsroom section…" />}>
        {tab === 'front' && <NewsFrontPage onOpenArticle={openArticle} />}
        {tab === 'tape' && <TapeTab />}
        {tab === 'gazette' && (
          <GazetteTab
            issueNumber={issueNumber}
            onSelectIssue={selectIssue}
            onOpenArticle={openArticle}
          />
        )}
        {tab === 'wires' && <WiresTab />}
        {tab === 'calendar' && <CalendarTab />}
      </Suspense>

      <NewsArticleModal articleId={articleParam} onClose={closeArticle} />
    </div>
  )
}
