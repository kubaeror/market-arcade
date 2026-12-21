import { useEffect, useMemo, useState } from 'react'
import { Link } from 'react-router-dom'
import { ChevronDown, ChevronUp, Pin, PinOff, ScrollText } from 'lucide-react'

import type { QuestView } from '../../api/types'
import { useQuestActions } from '../../hooks/useQuestActions'
import { useQuests } from '../../hooks/progressionQueries'
import { useWorldNow } from '../../hooks/useWorldNow'
import { cn } from '../../lib/cn'
import { formatCountdown } from '../../lib/format'
import { questCategoryLabel, questStatusMeta } from '../../lib/quests'
import { readString, writeString } from '../../lib/storage'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { QuestChoiceModal } from './QuestChoiceModal'
import { QuestObjectives } from './QuestObjectives'
import { RewardChips } from './QuestRewards'
import { InlineError } from '../ui/States'

const TRACKER_KEY = 'vault_quest_tracker_open'

/** Sticky shell tracker for pinned quests (max 5 tracked server-side). */
export function QuestTracker() {
  const questsQuery = useQuests({ tracked: true })
  const worldNow = useWorldNow()
  const actions = useQuestActions()
  const [open, setOpen] = useState(() => readString(TRACKER_KEY, 'local') !== '0')
  const [claimQuest, setClaimQuest] = useState<QuestView | null>(null)
  const [choiceQuest, setChoiceQuest] = useState<QuestView | null>(null)
  const [actionError, setActionError] = useState<unknown>(null)

  useEffect(() => {
    writeString(TRACKER_KEY, open ? '1' : '0', 'local')
  }, [open])

  const tracked = useMemo(() => {
    const items = questsQuery.data?.items ?? []
    const openOrder: Record<string, number> = {
      completed: 0,
      choice_required: 1,
      active: 2,
      available: 3,
      claimed: 4,
      expired: 5,
      declined: 6,
    }
    return items
      .filter((quest) => quest.tracked)
      .sort((a, b) => (openOrder[a.status] ?? 9) - (openOrder[b.status] ?? 9) || a.id.localeCompare(b.id))
  }, [questsQuery.data?.items])

  if (questsQuery.isLoading || questsQuery.isError || tracked.length === 0) {
    return null
  }

  const readyCount = tracked.filter(
    (quest) => quest.status === 'completed' || quest.status === 'choice_required',
  ).length
  const pendingClaim = actions.claim.isPending
  const claimError =
    actions.claim.isError && actions.claim.variables?.id === claimQuest?.id ? actions.claim.error : actionError

  return (
    <>
      <div
        className="fixed bottom-3 left-3 z-30 w-[min(360px,calc(100vw-1.5rem))] sm:bottom-4 sm:left-4"
        data-testid="quest-tracker"
      >
        {open ? (
          <div className="overflow-hidden rounded-2xl border border-lavender/30 bg-[#10151cf5] shadow-pop backdrop-blur">
            <header className="flex items-center justify-between gap-2 border-b border-line bg-lavender/[0.06] px-3 py-2">
              <button
                type="button"
                onClick={() => setOpen(false)}
                className="flex min-w-0 flex-1 items-center gap-2 text-left"
                aria-label="Collapse quest tracker"
              >
                <span className="flex size-7 items-center justify-center rounded-lg border border-lavender/35 bg-lavender/12 text-lavender">
                  <ScrollText className="size-3.5" aria-hidden />
                </span>
                <span className="min-w-0">
                  <span className="block truncate font-display text-xs font-semibold text-text">
                    Quest tracker
                  </span>
                  <span className="block text-[10px] text-text3">
                    {tracked.length} pinned{readyCount > 0 ? ` · ${readyCount} ready` : ''}
                  </span>
                </span>
              </button>
              <div className="flex items-center gap-1">
                {readyCount > 0 && <Badge tone="profit">{readyCount} ready</Badge>}
                <button
                  type="button"
                  onClick={() => setOpen(false)}
                  className="rounded p-1 text-text3 hover:text-text"
                  aria-label="Collapse quest tracker"
                >
                  <ChevronDown className="size-4" aria-hidden />
                </button>
              </div>
            </header>
            <ul className="max-h-[min(460px,55vh)] divide-y divide-line/70 overflow-y-auto">
              {tracked.map((quest) => {
                const status = questStatusMeta(quest.status)
                const remaining = quest.expires_at_ms != null ? quest.expires_at_ms - worldNow : null
                return (
                  <li key={quest.id} className="space-y-2 px-3 py-2.5">
                    <div className="flex items-start justify-between gap-2">
                      <div className="min-w-0">
                        <p className="flex flex-wrap items-center gap-1.5">
                          <Link
                            to="/quests"
                            className="truncate font-display text-[11px] font-semibold text-text hover:text-lavender"
                          >
                            {quest.title}
                          </Link>
                          <Badge tone={status.tone} className="px-1.5 py-0 text-[9px]">
                            {status.label}
                          </Badge>
                        </p>
                        <p className="mt-0.5 flex flex-wrap items-center gap-x-2 text-[9px] text-text3">
                          <span>{questCategoryLabel(quest.category)}</span>
                          {remaining != null && remaining > 0 && (
                            <span className="num">expires {formatCountdown(remaining)}</span>
                          )}
                        </p>
                      </div>
                      <button
                        type="button"
                        title="Unpin from tracker"
                        aria-label={`Unpin ${quest.title} from tracker`}
                        disabled={actions.track.isPending && actions.track.variables?.quest.id === quest.id}
                        onClick={() => {
                          setActionError(null)
                          actions.track.mutate({ quest, tracked: false })
                        }}
                        className="rounded p-1 text-text3 hover:text-text"
                      >
                        <PinOff className="size-3.5" aria-hidden />
                      </button>
                    </div>
                    <QuestObjectives
                      objectives={quest.objectives.slice(0, 3)}
                      optionalObjectives={quest.optional_objectives.slice(0, 1)}
                      compact
                    />
                    {(quest.status === 'completed' || quest.status === 'choice_required') && (
                      <div className="flex justify-end gap-1.5 pt-0.5">
                        {quest.status === 'choice_required' && (
                          <Button
                            size="xs"
                            variant="primary"
                            onClick={() => setChoiceQuest(quest)}
                          >
                            Make choice
                          </Button>
                        )}
                        {quest.status === 'completed' && (
                          <Button
                            size="xs"
                            variant="success"
                            loading={pendingClaim && actions.claim.variables?.id === quest.id}
                            onClick={() => {
                              setActionError(null)
                              setClaimQuest(quest)
                            }}
                          >
                            Claim reward
                          </Button>
                        )}
                      </div>
                    )}
                  </li>
                )
              })}
            </ul>
            <div className="flex items-center justify-between border-t border-line px-3 py-1.5 text-[10px] text-text3">
              <span className="inline-flex items-center gap-1">
                <Pin className="size-3 text-lavender" aria-hidden /> Pinned quests persist on the server
              </span>
              <Link to="/quests" className="font-semibold text-lavender-dim hover:underline">
                Open Quests
              </Link>
            </div>
          </div>
        ) : (
          <button
            type="button"
            onClick={() => setOpen(true)}
            className={cn(
              'flex items-center gap-2 rounded-full border border-lavender/35 bg-[#10151cf0] px-3 py-2 text-xs font-semibold text-text shadow-pop backdrop-blur transition-colors hover:border-lavender/60',
            )}
            aria-label="Expand quest tracker"
          >
            <ScrollText className="size-4 text-lavender" aria-hidden />
            Quest tracker
            <span className="num text-[10px] text-text3">{tracked.length}</span>
            {readyCount > 0 && <Badge tone="profit" className="px-1.5 py-0 text-[9px]">{readyCount} ready</Badge>}
            <ChevronUp className="size-3.5 text-text3" aria-hidden />
          </button>
        )}
      </div>

      <ConfirmDialog
        open={claimQuest != null}
        onClose={() => {
          if (!pendingClaim) {
            setClaimQuest(null)
          }
        }}
        title={claimQuest ? `Claim rewards for “${claimQuest.title}”?` : 'Claim reward'}
        description="Rewards are minted once and atomically. Loot receives cost basis equal to FVM at receipt with a 6-hour reward lock."
        confirmLabel="Claim reward"
        variant="success"
        loading={pendingClaim}
        onConfirm={() => {
          if (claimQuest) {
            actions.claim.mutate(claimQuest, {
              onSuccess: () => {
                setClaimQuest(null)
                setActionError(null)
              },
            })
          }
        }}
      >
        {claimQuest && (
          <div className="space-y-2">
            <RewardChips rewards={claimQuest.rewards} />
            {claimError != null && <InlineError error={claimError} />}
          </div>
        )}
      </ConfirmDialog>

      <QuestChoiceModal
        quest={choiceQuest}
        open={choiceQuest != null}
        contactNames={{}}
        actions={actions}
        onClose={() => setChoiceQuest(null)}
      />
    </>
  )
}
