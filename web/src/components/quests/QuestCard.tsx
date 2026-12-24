import { useState } from 'react'
import {
  CheckCircle2,
  Clock3,
  Gift,
  Pin,
  PinOff,
  Route,
  ScrollText,
  Sparkles,
  UserRound,
} from 'lucide-react'

import type { QuestView } from '../../api/types'
import type { QuestActions } from '../../hooks/useQuestActions'
import { cn } from '../../lib/cn'
import { formatCountdown, humanizeKey } from '../../lib/format'
import {
  prerequisiteSummary,
  questCategoryLabel,
  questStatusMeta,
  romanAct,
} from '../../lib/quests'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Card } from '../ui/Card'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { InlineError } from '../ui/States'
import { QuestChoiceModal } from './QuestChoiceModal'
import { QuestObjectives } from './QuestObjectives'
import { RewardChips } from './QuestRewards'

const CATEGORY_TONE: Record<string, 'lavender' | 'lavender-dim' | 'info' | 'profit' | 'warn' | 'outline'> = {
  campaign: 'lavender',
  contact: 'lavender-dim',
  weekly: 'info',
  daily: 'profit',
  job: 'warn',
  armory: 'lavender',
  legacy: 'outline',
}

export function QuestCard({
  quest,
  contactNames,
  nowMs,
  actions,
  highlight = false,
}: {
  quest: QuestView
  contactNames: Record<string, string>
  nowMs: number
  actions: QuestActions
  highlight?: boolean
}) {
  const [choiceOpen, setChoiceOpen] = useState(false)
  const [confirm, setConfirm] = useState<'accept' | 'decline' | 'claim' | null>(null)
  const status = questStatusMeta(quest.status)
  const isBoard = quest.visibility === 'board' || ['daily', 'job', 'legacy'].includes(quest.category)
  const canTrack = ['active', 'choice_required', 'completed'].includes(quest.status)
  const remainingMs = quest.expires_at_ms != null ? quest.expires_at_ms - nowMs : null
  const expiresSoon = remainingMs != null && remainingMs > 0 && remainingMs <= 3_600_000
  const expired = remainingMs != null && remainingMs <= 0
  const pending =
    (actions.accept.isPending && actions.accept.variables?.id === quest.id) ||
    (actions.decline.isPending && actions.decline.variables?.id === quest.id) ||
    (actions.claim.isPending && actions.claim.variables?.id === quest.id) ||
    (actions.choose.isPending && actions.choose.variables?.quest.id === quest.id) ||
    (actions.track.isPending && actions.track.variables?.quest.id === quest.id)

  const actionErrors = [
    actions.accept.isError && actions.accept.variables?.id === quest.id ? actions.accept.error : null,
    actions.decline.isError && actions.decline.variables?.id === quest.id ? actions.decline.error : null,
    actions.claim.isError && actions.claim.variables?.id === quest.id ? actions.claim.error : null,
    actions.choose.isError && actions.choose.variables?.quest.id === quest.id ? actions.choose.error : null,
    actions.track.isError && actions.track.variables?.quest.id === quest.id ? actions.track.error : null,
  ].filter((error): error is NonNullable<typeof error> => error != null)
  const firstError = actionErrors[0]

  const giverName = contactNames[quest.giver] ?? humanizeKey(quest.giver)
  const prereqs = prerequisiteSummary(quest.prerequisites)

  const primaryAction = () => {
    if (quest.status === 'available') {
      if (isBoard) {
        return (
          <>
            <Button
              variant="ghost"
              size="sm"
              disabled={pending}
              onClick={() => setConfirm('decline')}
            >
              Decline
            </Button>
            <Button variant="primary" size="sm" disabled={pending} onClick={() => setConfirm('accept')}>
              {quest.category === 'job' ? 'Accept job' : quest.category === 'daily' || quest.category === 'legacy' ? 'Sign contract' : 'Accept quest'}
            </Button>
          </>
        )
      }
      return <Badge tone="outline">Unlocks automatically</Badge>
    }
    if (quest.status === 'choice_required') {
      return (
        <Button
          variant="primary"
          size="sm"
          disabled={pending}
          leftIcon={<ScrollText className="size-3.5" />}
          onClick={() => setChoiceOpen(true)}
        >
          Make choice
        </Button>
      )
    }
    if (quest.status === 'completed') {
      return (
        <Button
          variant="success"
          size="sm"
          disabled={pending}
          leftIcon={<Gift className="size-3.5" />}
          onClick={() => setConfirm('claim')}
        >
          Claim reward
        </Button>
      )
    }
    return null
  }

  return (
    <>
      <Card
        className={cn(
          'flex flex-col gap-3 transition-colors',
          highlight && 'border-lavender/30 bg-lavender/[0.03]',
          quest.status === 'completed' && 'border-profit/25',
          quest.status === 'choice_required' && 'border-warn/30',
        )}
        data-testid="quest-card"
        data-quest={quest.id}
      >
        <header className="flex items-start justify-between gap-3">
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-1.5">
              <Badge tone={CATEGORY_TONE[quest.category] ?? 'outline'}>
                {questCategoryLabel(quest.category)}
              </Badge>
              {quest.chapter != null && (
                <Badge tone="outline">
                  Ch. {quest.chapter}
                  {quest.act != null ? ` · Act ${romanAct(quest.act)}` : ''}
                </Badge>
              )}
              {quest.path && (
                <Badge tone="outline" className="gap-1">
                  <Route className="size-2.5" aria-hidden /> {humanizeKey(quest.path)}
                </Badge>
              )}
              {quest.contact_questline && (
                <Badge tone="neutral">
                  {quest.milestone === 0 || quest.milestone == null
                    ? 'Intro'
                    : `Milestone ${quest.milestone}`}
                </Badge>
              )}
              {quest.repeatable && <Badge tone="outline">Repeatable</Badge>}
              {quest.requires_active_path && <Badge tone="warn">Path required</Badge>}
            </div>
            <h3 className="mt-1.5 font-display text-sm leading-snug font-semibold text-text">
              {quest.title}
            </h3>
            <p className="mt-1 text-[11px] leading-relaxed text-text2">{quest.description}</p>
            <p className="mt-1 flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[10px] text-text3">
              <span className="inline-flex items-center gap-1">
                <UserRound className="size-3" aria-hidden /> {giverName}
              </span>
              <span className="num">{quest.id}</span>
              {quest.period_key && <span>{quest.period_key}</span>}
            </p>
          </div>
          <div className="flex shrink-0 flex-col items-end gap-1.5">
            <Badge tone={status.tone}>{status.label}</Badge>
            {quest.tracked && (
              <Badge tone="lavender" className="gap-1">
                <Pin className="size-2.5" aria-hidden /> Tracked
              </Badge>
            )}
            {remainingMs != null && ['active', 'available', 'choice_required', 'completed'].includes(quest.status) && (
              <span
                className={cn(
                  'num inline-flex items-center gap-1 text-[10px]',
                  expired ? 'text-loss' : expiresSoon ? 'text-warn' : 'text-text3',
                )}
              >
                <Clock3 className="size-3" aria-hidden />
                {expired ? 'Expired' : formatCountdown(remainingMs)}
              </span>
            )}
            {quest.optional_objectives.length > 0 && (
              <Badge tone={quest.optional_done ? 'profit' : 'outline'} className="gap-1 text-micro">
                {quest.optional_done && <CheckCircle2 className="size-2.5" aria-hidden />}
                Bonus {quest.optional_done ? 'done' : 'optional'}
              </Badge>
            )}
          </div>
        </header>

        <QuestObjectives
          objectives={quest.objectives}
          optionalObjectives={quest.optional_objectives}
        />

        <div className="flex flex-wrap items-start gap-2 rounded-xl border border-line bg-bg/40 px-3 py-2">
          <span className="micro-label flex shrink-0 items-center gap-1 pt-0.5 text-micro text-text3">
            <Sparkles className="size-3 text-lavender" aria-hidden /> Rewards
          </span>
          <RewardChips rewards={quest.rewards} contactNames={contactNames} compact className="flex-1" />
        </div>

        {quest.choices.length > 0 && quest.status !== 'claimed' && (
          <p className="flex items-center gap-1.5 text-[10px] text-text3">
            <ScrollText className="size-3 text-warn" aria-hidden />
            Branching choice: {quest.choices.length} option{quest.choices.length === 1 ? '' : 's'}
            {quest.chosen_choice ? ` · chose ${quest.chosen_choice}` : ' — choice required before completion'}
          </p>
        )}
        {prereqs.length > 0 && quest.status === 'available' && (
          <p className="text-[10px] text-text3">Prerequisites: {prereqs.join(' · ')}</p>
        )}
        {quest.journal && quest.status === 'claimed' && (
          <p className="border-l-2 border-line pl-2 text-[11px] leading-relaxed text-text3 italic">
            “{quest.journal}”
          </p>
        )}
        {firstError != null && <InlineError error={firstError} />}

        {(primaryAction() != null || canTrack) && (
          <footer className="mt-auto flex flex-wrap items-center justify-end gap-2 border-t border-line pt-3">
            {canTrack && (
              <Button
                variant={quest.tracked ? 'secondary' : 'ghost'}
                size="sm"
                disabled={pending}
                leftIcon={
                  quest.tracked ? <PinOff className="size-3.5" /> : <Pin className="size-3.5" />
                }
                onClick={() => actions.track.mutate({ quest, tracked: !quest.tracked })}
              >
                {quest.tracked ? 'Tracked' : 'Track'}
              </Button>
            )}
            {primaryAction()}
          </footer>
        )}
      </Card>

      <QuestChoiceModal
        quest={quest}
        open={choiceOpen}
        contactNames={contactNames}
        actions={actions}
        onClose={() => setChoiceOpen(false)}
      />

      <ConfirmDialog
        open={confirm === 'accept'}
        onClose={() => {
          if (!pending) {
            setConfirm(null)
          }
        }}
        title={`Accept “${quest.title}”?`}
        description="Accepted board quests occupy an active slot until completed, expired or declined. Progress counts from activation."
        confirmLabel={quest.category === 'job' ? 'Accept job' : 'Sign contract'}
        variant="primary"
        loading={pending}
        onConfirm={() => actions.accept.mutate(quest, { onSuccess: () => setConfirm(null) })}
      >
        <div className="space-y-2 text-xs text-text2">
          <p className="text-[11px] text-text3">
            {quest.objectives.length} objective{quest.objectives.length === 1 ? '' : 's'}
            {quest.expires_at_ms != null ? ` · expires ${formatCountdown(Math.max(0, quest.expires_at_ms - nowMs))}` : ''}
          </p>
          {firstError != null && <InlineError error={firstError} />}
        </div>
      </ConfirmDialog>

      <ConfirmDialog
        open={confirm === 'decline'}
        onClose={() => {
          if (!pending) {
            setConfirm(null)
          }
        }}
        title={`Decline “${quest.title}”?`}
        description="The offer is hidden until the next reset cycle; a replacement may appear in the pool."
        confirmLabel="Decline offer"
        variant="danger"
        loading={pending}
        onConfirm={() => actions.decline.mutate(quest, { onSuccess: () => setConfirm(null) })}
      >
        {firstError != null && <InlineError error={firstError} />}
      </ConfirmDialog>

      <ConfirmDialog
        open={confirm === 'claim'}
        onClose={() => {
          if (!pending) {
            setConfirm(null)
          }
        }}
        title={`Claim rewards for “${quest.title}”?`}
        description="Rewards are minted once and atomically. Loot receives cost basis equal to FVM at receipt with a 6-hour reward lock."
        confirmLabel="Claim reward"
        variant="success"
        loading={pending}
        onConfirm={() => actions.claim.mutate(quest, { onSuccess: () => setConfirm(null) })}
      >
        <div className="space-y-2">
          <RewardChips rewards={quest.rewards} contactNames={contactNames} />
          {quest.optional_done && (
            <p className="text-[11px] text-profit">
              Optional bonus objectives complete — bonus rewards are included automatically.
            </p>
          )}
          {firstError != null && <InlineError error={firstError} />}
        </div>
      </ConfirmDialog>
    </>
  )
}
