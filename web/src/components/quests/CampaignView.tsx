import { useMemo, useState } from 'react'
import { BookOpen, Check, Lock, Route, Sparkles } from 'lucide-react'

import type { CampaignProgress, QuestView } from '../../api/types'
import type { QuestActions } from '../../hooks/useQuestActions'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import { cn } from '../../lib/cn'
import { progressLabel } from './questUtils'
import { humanizeKey } from '../../lib/format'
import { romanAct } from '../../lib/quests'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Panel } from '../ui/Card'
import { ProgressBar } from '../ui/ProgressBar'
import { EmptyState } from '../ui/States'
import { QuestCard } from './QuestCard'

const ACTS = [
  { act: 1, title: 'Entry', chapters: [1, 2, 3, 4] },
  { act: 2, title: 'Order Flow', chapters: [5, 6, 7, 8] },
  { act: 3, title: 'The Great Game', chapters: [9, 10, 11, 12] },
  { act: 4, title: 'Finale', chapters: [13, 14, 15, 16] },
] as const

export function CampaignView({
  quests,
  campaign,
  activePath,
  activePathName,
  contactNames,
  nowMs,
  actions,
  onOpenJournal,
}: {
  quests: QuestView[]
  campaign: CampaignProgress
  activePath: string | null
  activePathName: string | null
  contactNames: Record<string, string>
  nowMs: number
  actions: QuestActions
  onOpenJournal: () => void
}) {
  const [selectedChapter, setSelectedChapter] = useState<number>(campaign.current_chapter)

  useResetOnChange(campaign.current_chapter, () => {
    setSelectedChapter((current) => {
      if (current === campaign.current_chapter) {
        return current
      }
      // Follow the campaign when the player has not manually picked a chapter.
      return current < campaign.current_chapter ? campaign.current_chapter : current
    })
  })

  const byChapter = useMemo(() => {
    const map = new Map<number, QuestView[]>()
    for (const quest of quests) {
      if (quest.chapter == null) {
        continue
      }
      const list = map.get(quest.chapter) ?? []
      list.push(quest)
      map.set(quest.chapter, list)
    }
    for (const list of map.values()) {
      list.sort((a, b) => {
        const order = { active: 0, choice_required: 1, completed: 2, available: 3, claimed: 4, expired: 5, declined: 6 }
        return (order[a.status] ?? 9) - (order[b.status] ?? 9) || a.id.localeCompare(b.id)
      })
    }
    return map
  }, [quests])

  const completedSet = useMemo(() => new Set(campaign.completed_chapters), [campaign.completed_chapters])
  const chapterQuests = byChapter.get(selectedChapter) ?? []
  const selectedCompleted = completedSet.has(selectedChapter)
  const selectedCurrent = selectedChapter === campaign.current_chapter && !selectedCompleted
  const pathLocked = selectedChapter >= 13 && !activePath
  const chapterProgress = Math.round((completedSet.size / 16) * 100)
  const selectedCounts = progressLabel(chapterQuests)

  const chapterIsLocked = (chapter: number) => {
    if (chapter >= 13 && !activePath && campaign.current_chapter < 13) {
      return true
    }
    return chapter > campaign.current_chapter && !completedSet.has(chapter)
  }

  const chapterStatusLabel = (chapter: number): string => {
    if (completedSet.has(chapter)) {
      return 'Completed'
    }
    if (chapter === campaign.current_chapter) {
      return 'Current'
    }
    if (chapterIsLocked(chapter)) {
      return chapter >= 13 && !activePath ? 'Needs path' : 'Locked'
    }
    return 'Open'
  }

  return (
    <div className="space-y-4">
      <Panel
        tone="lavender"
        title="The Vault Files · Campaign"
        subtitle={`Act ${romanAct(campaign.current_act)} · Chapter ${campaign.current_chapter} of 16${activePathName ? ` · ${activePathName} path` : ''}`}
        icon={<BookOpen className="size-4" />}
        action={
          <Button
            variant="secondary"
            size="sm"
            leftIcon={<BookOpen className="size-3.5" />}
            onClick={onOpenJournal}
          >
            Open journal
          </Button>
        }
      >
        <div className="space-y-4">
          <div className="flex flex-wrap items-center justify-between gap-2 text-[11px]">
            <span className="text-text3">
              <span className="num text-text2">{completedSet.size}</span> / 16 chapters completed ·{' '}
              <span className="num text-text2">{byChapter.size}</span> chapter{byChapter.size === 1 ? '' : 's'} in
              your current pool
            </span>
            <Badge tone={chapterProgress >= 100 ? 'profit' : 'lavender'}>{chapterProgress}% campaign</Badge>
          </div>
          <ProgressBar value={chapterProgress} max={100} tone="lavender" size="md" />

          <div className="grid gap-3 lg:grid-cols-4">
            {ACTS.map((act) => {
              const activeAct = act.act === campaign.current_act
              const actDone = act.chapters.every((chapter) => completedSet.has(chapter))
              return (
                <section
                  key={act.act}
                  className={cn(
                    'rounded-2xl border p-3',
                    activeAct ? 'border-lavender/35 bg-lavender/[0.04]' : 'border-line bg-bg/40',
                  )}
                >
                  <div className="flex items-center justify-between gap-2">
                    <div>
                      <p className="micro-label text-[10px] text-text3">Act {romanAct(act.act)}</p>
                      <p className="font-display text-xs font-semibold text-text">{act.title}</p>
                    </div>
                    {actDone ? (
                      <Badge tone="profit" className="gap-1">
                        <Check className="size-3" aria-hidden /> Clear
                      </Badge>
                    ) : activeAct ? (
                      <Badge tone="lavender">Current</Badge>
                    ) : (
                      <Badge tone="outline">Locked</Badge>
                    )}
                  </div>
                  <div className="relative mt-3 space-y-1.5">
                    <span
                      aria-hidden
                      className="absolute top-3 bottom-3 left-[13px] w-px bg-line"
                    />
                    {act.chapters.map((chapter) => {
                      const completed = completedSet.has(chapter)
                      const current = chapter === campaign.current_chapter && !completed
                      const count = byChapter.get(chapter)?.length ?? 0
                      const selected = selectedChapter === chapter
                      return (
                        <button
                          key={chapter}
                          type="button"
                          onClick={() => setSelectedChapter(chapter)}
                          aria-pressed={selected}
                          data-chapter={chapter}
                          className={cn(
                            'relative flex w-full items-center gap-2.5 rounded-xl border px-2 py-1.5 text-left transition-colors',
                            selected
                              ? 'border-lavender/55 bg-lavender/[0.06]'
                              : 'border-transparent hover:border-line-strong hover:bg-white/[0.02]',
                          )}
                        >
                          <span
                            className={cn(
                              'num relative z-10 flex size-[27px] shrink-0 items-center justify-center rounded-full border text-[10px] font-bold',
                              completed
                                ? 'border-profit/45 bg-profit/15 text-profit'
                                : current
                                  ? 'border-lavender bg-lavender/20 text-lavender shadow-[0_0_14px_-4px_rgba(128,108,245,0.8)]'
                                  : 'border-line bg-surface text-text3',
                            )}
                          >
                            {completed ? <Check className="size-3.5" aria-hidden /> : chapter}
                          </span>
                          <span className="min-w-0 flex-1">
                            <span
                              className={cn(
                                'block truncate font-display text-[11px] font-semibold',
                                selected ? 'text-text' : 'text-text2',
                              )}
                            >
                              Chapter {chapter}
                              {chapter >= 13 && activePathName ? ` · ${activePathName}` : ''}
                            </span>
                            <span className="block text-[10px] text-text3">
                              {count > 0
                                ? `${count} quest${count === 1 ? '' : 's'} in pool`
                                : chapterStatusLabel(chapter)}
                            </span>
                          </span>
                          {chapterIsLocked(chapter) && (
                            <Lock className="size-3 shrink-0 text-text3" aria-hidden />
                          )}
                        </button>
                      )
                    })}
                  </div>
                </section>
              )
            })}
          </div>
        </div>
      </Panel>

      <div className="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h2 className="flex items-center gap-2 font-display text-base font-semibold text-text">
            Chapter {selectedChapter}
            <Badge tone={selectedCompleted ? 'profit' : selectedCurrent ? 'lavender' : 'outline'}>
              {selectedCompleted ? 'Completed' : selectedCurrent ? 'Active chapter' : chapterStatusLabel(selectedChapter)}
            </Badge>
            {activePathName && selectedChapter >= 13 && (
              <Badge tone="lavender-dim" className="gap-1">
                <Route className="size-3" aria-hidden /> {activePathName} variant
              </Badge>
            )}
          </h2>
          <p className="mt-0.5 text-[11px] text-text3">
            {selectedCounts || 'No quests from this chapter are currently in your selection pool.'}
          </p>
        </div>
        {selectedChapter !== campaign.current_chapter && (
          <Button variant="secondary" size="sm" onClick={() => setSelectedChapter(campaign.current_chapter)}>
            Jump to current chapter
          </Button>
        )}
      </div>

      {pathLocked ? (
        <EmptyState
          icon={<Route className="size-5" />}
          title="Path chapter locked"
          description="Campaign chapters 13–16 branch by path. Reach chapter 8 and declare Architect, Curator, Syndicate or Signal in the Paths tab to open these chapters; changing paths later is free and preserves progress."
        />
      ) : chapterQuests.length === 0 ? (
        <EmptyState
          icon={<Lock className="size-5" />}
          title={`No quests available for Chapter ${selectedChapter} yet`}
          description={
            selectedChapter > campaign.current_chapter
              ? `Complete the current chapter (Chapter ${campaign.current_chapter}) to advance the campaign and unlock Chapter ${selectedChapter}.`
              : selectedCompleted
                ? 'This chapter is already cleared. Later chapters unlock as you progress the campaign.'
                : 'This chapter has no active quests in the current pool. Check the current chapter or refresh shortly.'
          }
          action={
            selectedChapter !== campaign.current_chapter ? (
              <Button size="sm" variant="primary" onClick={() => setSelectedChapter(campaign.current_chapter)}>
                Go to Chapter {campaign.current_chapter}
              </Button>
            ) : undefined
          }
        />
      ) : (
        <div className="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
          {chapterQuests.map((quest) => (
            <QuestCard
              key={quest.id}
              quest={quest}
              contactNames={contactNames}
              nowMs={nowMs}
              actions={actions}
              highlight={
                quest.status === 'active' ||
                quest.status === 'completed' ||
                quest.status === 'choice_required'
              }
            />
          ))}
        </div>
      )}

      <p className="flex items-center gap-1.5 text-[10px] text-text3">
        <Sparkles className="size-3 text-lavender" aria-hidden /> Campaign quests auto-activate when their chapter opens.
        Chapter 16 has a distinct finale and capstone per declared path
        {activePath ? ` (${humanizeKey(activePath)}).` : '.'}
      </p>
    </div>
  )
}
