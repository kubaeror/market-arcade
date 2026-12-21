import { Award, BookOpen, ScrollText, Star } from 'lucide-react'

import type { CampaignProgress } from '../../api/types'
import { humanizeKey } from '../../lib/format'
import { romanAct } from '../../lib/quests'
import { Badge } from '../../components/ui/Badge'
import { Button } from '../../components/ui/Button'
import { ProgressBar } from '../../components/ui/ProgressBar'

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
      <section className="relative overflow-hidden rounded-panel border border-line bg-surface shadow-card">
        <div
          aria-hidden
          className="pointer-events-none absolute inset-0"
          style={{
            background:
              'radial-gradient(70% 120% at 5% 0%, rgba(128,108,245,0.16), transparent 58%), radial-gradient(65% 110% at 95% 0%, rgba(183,167,255,0.12), transparent 62%), linear-gradient(125deg, #221f2c 0%, #16141d 62%, #221f2c 100%)',
          }}
        />
        <div className="relative grid gap-5 p-4 lg:grid-cols-[minmax(0,1fr)_430px] lg:items-center lg:p-5">
          <div className="flex items-start gap-3.5">
            <span className="flex size-11 shrink-0 items-center justify-center rounded-2xl border border-lavender/35 bg-lavender/10 text-lavender shadow-[0_0_28px_-10px_rgba(128,108,245,0.8)]">
              <ScrollText className="size-5.5" aria-hidden />
            </span>
            <div>
              <p className="micro-label text-lavender/80">Progression · The Vault Files</p>
              <h1 className="mt-1 font-display text-xl font-bold tracking-tight text-text sm:text-2xl">
                Quests, Paths, Contracts &amp; Legacy
              </h1>
              <p className="mt-1 max-w-2xl text-xs leading-relaxed text-text2">
                Follow the four-act campaign, declare a skill path, stack weekly missions and daily contracts, run
                contact questlines, complete Armory challenges and take repeatable Legacy contracts once a capstone
                is claimed.
              </p>
              <div className="mt-2 flex flex-wrap items-center gap-1.5">
                {campaign && (
                  <>
                    <Badge tone="lavender">
                      Act {romanAct(campaign.current_act)} · Chapter {campaign.current_chapter}/16
                    </Badge>
                    <Badge tone={campaign.paths_unlocked ? 'lavender-dim' : 'outline'}>
                      {campaign.paths_unlocked ? 'Paths unlocked' : 'Paths at chapter 8'}
                    </Badge>
                    <Badge tone={campaign.legacy_unlocked ? 'profit' : 'outline'}>
                      {campaign.legacy_unlocked ? 'Legacy unlocked' : 'Legacy locked'}
                    </Badge>
                  </>
                )}
                {activePathName && <Badge tone="lavender-dim">Path: {activePathName}</Badge>}
                {periodLabel && <Badge tone="outline">{periodLabel}</Badge>}
              </div>
            </div>
          </div>

          <div className="space-y-3 rounded-2xl border border-line bg-bg/55 p-4">
            <div className="flex items-start justify-between gap-3">
              <div>
                <p className="micro-label flex items-center gap-1.5 text-text3">
                  <Star className="size-3.5 text-lavender" aria-hidden /> Profile progression
                </p>
                <p className="mt-1 flex items-baseline gap-1.5">
                  <span className="num font-display text-2xl font-bold text-text">
                    {profileXp != null ? profileXp.toLocaleString('en-US') : '—'}
                  </span>
                  <span className="text-[11px] text-text3">quest XP earned</span>
                </p>
              </div>
              <Button
                variant="secondary"
                size="sm"
                leftIcon={<BookOpen className="size-3.5" />}
                onClick={() => onOpenJournal()}
              >
                Open journal
              </Button>
            </div>
            <div className="grid grid-cols-4 gap-1.5 text-center">
              <div className="rounded-lg border border-line bg-surface/60 px-1.5 py-1.5">
                <p className="text-[9px] tracking-wide text-text3 uppercase">Ready</p>
                <p className="num mt-0.5 text-sm font-semibold text-profit">{counts.ready}</p>
              </div>
              <div className="rounded-lg border border-line bg-surface/60 px-1.5 py-1.5">
                <p className="text-[9px] tracking-wide text-text3 uppercase">Active</p>
                <p className="num mt-0.5 text-sm font-semibold text-lavender">{counts.active}</p>
              </div>
              <div className="rounded-lg border border-line bg-surface/60 px-1.5 py-1.5">
                <p className="text-[9px] tracking-wide text-text3 uppercase">Available</p>
                <p className="num mt-0.5 text-sm font-semibold text-lavender-dim">{counts.available}</p>
              </div>
              <div className="rounded-lg border border-line bg-surface/60 px-1.5 py-1.5">
                <p className="text-[9px] tracking-wide text-text3 uppercase">Claimed</p>
                <p className="num mt-0.5 text-sm font-semibold text-text2">{counts.claimed}</p>
              </div>
            </div>
            <div>
              <div className="flex items-center justify-between text-[10px] text-text3">
                <span className="flex items-center gap-1">
                  <Award className="size-3 text-lavender" aria-hidden /> Titles earned ({titles.length})
                </span>
                {campaign && (
                  <span className="num">
                    {campaign.completed_chapters.length}/16 chapters
                  </span>
                )}
              </div>
              {titles.length > 0 ? (
                <div className="mt-1.5 flex flex-wrap gap-1">
                  {titles.slice(0, 4).map((title) => (
                    <Badge key={title} tone="lavender" className="text-[9px]">
                      {humanizeKey(title)}
                    </Badge>
                  ))}
                  {titles.length > 4 && (
                    <Badge tone="outline" className="text-[9px]">
                      +{titles.length - 4} more
                    </Badge>
                  )}
                </div>
              ) : (
                <p className="mt-1 text-[10px] text-text3">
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
        </div>
      </section>
  )
}
