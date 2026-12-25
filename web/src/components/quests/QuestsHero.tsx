import { Award, BookOpen, ScrollText, Star } from 'lucide-react'

import type { CampaignProgress } from '../../api/types'
import { humanizeKey } from '../../lib/format'
import { romanAct } from '../../lib/quests'
import { PageHeader } from '../layout/PageHeader'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { ProgressBar } from '../ui/ProgressBar'

/** Quests page hero: campaign progression, active path, counts, XP and titles. */
export function QuestsHero({
  campaign,
  activePathName,
  periodLabel,
  profileXp,
  counts,
  titles,
  onOpenJournal,
}: {
  campaign: CampaignProgress | null
  activePathName: string | null
  periodLabel: string | null
  profileXp: number | null | undefined
  counts: { ready: number; active: number; available: number; claimed: number }
  titles: string[]
  onOpenJournal: () => void
}) {
  return (
    <PageHeader
      hero
      icon={<ScrollText className="size-5" aria-hidden />}
      eyebrow="Progression · The Vault Files"
      title="Quests, Paths, Contracts & Legacy"
      subtitle="Follow the four-act campaign, declare a skill path, stack weekly missions and daily contracts, run contact questlines, complete Armory challenges and take repeatable Legacy contracts once a capstone is claimed."
      badges={
        <>
          {campaign && (
            <>
              <Badge tone="lavender">
                Act {romanAct(campaign.current_act)} · Chapter {campaign.current_chapter}/16
              </Badge>
              <Badge tone={campaign.paths_unlocked ? 'info' : 'outline'}>
                {campaign.paths_unlocked ? 'Paths unlocked' : 'Paths at chapter 8'}
              </Badge>
              <Badge tone={campaign.legacy_unlocked ? 'profit' : 'outline'}>
                {campaign.legacy_unlocked ? 'Legacy unlocked' : 'Legacy locked'}
              </Badge>
            </>
          )}
          {activePathName && <Badge tone="info">Path: {activePathName}</Badge>}
          {periodLabel && <Badge tone="outline">{periodLabel}</Badge>}
        </>
      }
      actions={
        <Button
          variant="secondary"
          size="sm"
          leftIcon={<BookOpen className="size-3.5" />}
          onClick={() => onOpenJournal()}
        >
          Open journal
        </Button>
      }
    >
      <div className="max-w-2xl space-y-3 rounded-card border border-line bg-bg/55 p-4">
        <div className="flex items-start justify-between gap-3">
          <div>
            <p className="micro-label flex items-center gap-1.5 text-text3">
              <Star className="size-3.5 text-lavender" aria-hidden /> Profile progression
            </p>
            <p className="mt-1 flex items-baseline gap-1.5">
              <span className="num font-display text-2xl font-bold text-text">
                {profileXp != null ? profileXp.toLocaleString('en-US') : '—'}
              </span>
              <span className="text-micro text-text3">quest XP earned</span>
            </p>
          </div>
        </div>
        <div className="grid grid-cols-4 gap-1.5 text-center">
          <div className="rounded-card border border-line bg-surface/60 px-1.5 py-1.5">
            <p className="text-micro tracking-wide text-text3 uppercase">Ready</p>
            <p className="num mt-0.5 text-sm font-semibold text-profit">{counts.ready}</p>
          </div>
          <div className="rounded-card border border-line bg-surface/60 px-1.5 py-1.5">
            <p className="text-micro tracking-wide text-text3 uppercase">Active</p>
            <p className="num mt-0.5 text-sm font-semibold text-lavender">{counts.active}</p>
          </div>
          <div className="rounded-card border border-line bg-surface/60 px-1.5 py-1.5">
            <p className="text-micro tracking-wide text-text3 uppercase">Available</p>
            <p className="num mt-0.5 text-sm font-semibold text-lavender-dim">{counts.available}</p>
          </div>
          <div className="rounded-card border border-line bg-surface/60 px-1.5 py-1.5">
            <p className="text-micro tracking-wide text-text3 uppercase">Claimed</p>
            <p className="num mt-0.5 text-sm font-semibold text-text2">{counts.claimed}</p>
          </div>
        </div>
        <div>
          <div className="flex items-center justify-between text-micro text-text3">
            <span className="flex items-center gap-1">
              <Award className="size-3 text-lavender" aria-hidden /> Titles earned ({titles.length})
            </span>
            {campaign && (
              <span className="num">{campaign.completed_chapters.length}/16 chapters</span>
            )}
          </div>
          {titles.length > 0 ? (
            <div className="mt-1.5 flex flex-wrap gap-1">
              {titles.slice(0, 4).map((title) => (
                <Badge key={title} tone="lavender" className="text-micro">
                  {humanizeKey(title)}
                </Badge>
              ))}
              {titles.length > 4 && (
                <Badge tone="outline" className="text-micro">
                  +{titles.length - 4} more
                </Badge>
              )}
            </div>
          ) : (
            <p className="mt-1 text-micro text-text3">
              No titles yet — complete campaign milestones and capstones to earn them.
            </p>
          )}
          {campaign && (
            <ProgressBar
              value={campaign.completed_chapters.length}
              max={16}
              tone="lavender"
              size="xs"
              className="mt-2"
            />
          )}
        </div>
      </div>
    </PageHeader>
  )
}
