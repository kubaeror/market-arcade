import { Suspense, type ReactNode } from 'react'
import { useSearchParams } from 'react-router-dom'
import { BookOpen, CalendarClock, Flame, Newspaper, Radio, Rss } from 'lucide-react'

import type { NewsTab } from '../../lib/news'
import { NEWS_TABS, parseNewsTab } from '../../lib/news'
import type { GazetteTabProps } from '../../components/news/GazetteTab'
import type { NewsFrontPageProps } from '../../components/news/NewsFrontPage'
import { NewsArticleModal } from '../../components/news/NewsArticleModal'
import { lazyNamed } from '../../lib/lazyNamed'
import { SectionSkeleton } from '../../components/layout/RouteSkeleton'
import { CampaignBoomBadges } from '../../components/storefront/CampaignBoomBadges'
import { PageHeader } from '../../components/layout/PageHeader'
import { PageShell } from '../../components/layout/PageShell'
import { ButtonLink } from '../../components/ui/ButtonLink'
import { PageTabs } from '../../components/ui/Tabs'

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
    <PageShell width="wide">
      <PageHeader
        hero
        icon={<Newspaper className="size-5" aria-hidden />}
        eyebrow="Newsroom · Tape · Gazette · Wires"
        title="The market writes its own news."
        subtitle="Market Pulse and top movers, editorial headlines generated from real world data, the live Global Tape, four wire feeds, weekly Vault Gazette issues and the world calendar with rumours and countdowns."
        badges={<CampaignBoomBadges />}
        actions={
          <ButtonLink
            to="/sticker-boom"
            variant="secondary"
            size="sm"
            leftIcon={<Flame className="size-3.5 text-warn" aria-hidden />}
          >
            Open the Sticker Boom hub
          </ButtonLink>
        }
      />

      <div className="flex flex-wrap items-center justify-between gap-2">
        <PageTabs
          ariaLabel="Newsroom sections"
          variant="underline"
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
        <p className="hidden text-micro text-text3 sm:block">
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
    </PageShell>
  )
}
