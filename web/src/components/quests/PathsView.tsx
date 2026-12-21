import { useMemo, useState } from 'react'
import { useMutation } from '@tanstack/react-query'
import { useQueryClient } from '@tanstack/react-query'
import { Award, Briefcase, Check, Lock, Route, Shield, Users } from 'lucide-react'

import { errorMessage } from '../../api/client'
import { questsApi } from '../../api/endpoints'
import type { CampaignProgress, PathView, QuestView } from '../../api/types'
import { cn } from '../../lib/cn'
import { humanizeKey } from '../../lib/format'
import { invalidateProgression } from '../../lib/invalidation'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { Panel } from '../ui/Card'
import { InlineError } from '../ui/States'
import { useToast } from '../ui/ToastContext'

export function PathsView({
  paths,
  campaign,
  activePath,
  contactNames,
  quests,
  onOpenJobs,
}: {
  paths: PathView[]
  campaign: CampaignProgress | null
  activePath: string | null
  contactNames: Record<string, string>
  quests: QuestView[]
  onOpenJobs: () => void
}) {
  const queryClient = useQueryClient()
  const toast = useToast()
  const [confirmPath, setConfirmPath] = useState<PathView | null>(null)
  const [actionError, setActionError] = useState<unknown>(null)

  const declare = useMutation({
    mutationFn: async (path: PathView) => questsApi.declarePath(path.id),
    onSuccess: (path) => {
      invalidateProgression(queryClient)
      setConfirmPath(null)
      setActionError(null)
      toast.success(
        `Active path: ${path.name}. Trust, completed quests, flags, contacts and journal history are preserved.`,
        activePath ? 'Path changed' : 'Path declared',
      )
    },
    onError: (error) => {
      setActionError(error)
      toast.error(errorMessage(error), 'Could not declare path')
    },
  })

  const jobsByPath = useMemo(() => {
    const map = new Map<string, QuestView[]>()
    for (const quest of quests) {
      if (quest.category !== 'job' || !quest.path) {
        continue
      }
      const list = map.get(quest.path) ?? []
      list.push(quest)
      map.set(quest.path, list)
    }
    return map
  }, [quests])

  const pathsUnlocked = campaign?.paths_unlocked ?? false
  const currentChapter = campaign?.current_chapter ?? 1
  const activePathView = paths.find((path) => path.active)
  const activePathLabel = activePathView?.name ?? (activePath ? humanizeKey(activePath) : 'None declared')

  return (
    <div className="space-y-4">
      <Panel
        tone="lavender-dim"
        title="Skill Paths"
        subtitle="Architect, Curator, Syndicate and Signal — free to declare and switch"
        icon={<Route className="size-4" />}
      >
        <div className="space-y-3">
          <p className="text-xs leading-relaxed text-text2">
            Declaring a path filters campaign chapters 13–16 and the path job board toward your patrons’ specialty.
            Switching is always free and{' '}
            <span className="font-semibold text-text">never resets</span> contact trust, quests, flags, unlocks or
            journal history. All four capstones remain achievable on one profile.
          </p>
          <div className="grid gap-2 sm:grid-cols-3">
            <div className="rounded-xl border border-line bg-bg/50 px-3 py-2">
              <p className="text-[9px] tracking-wide text-text3 uppercase">Active path</p>
              <p className="mt-0.5 font-display text-sm font-semibold text-lavender-dim">
                {activePathLabel}
              </p>
            </div>
            <div className="rounded-xl border border-line bg-bg/50 px-3 py-2">
              <p className="text-[9px] tracking-wide text-text3 uppercase">Declaration gate</p>
              <p className="mt-0.5 text-sm font-semibold text-text">
                {pathsUnlocked ? 'Unlocked' : `Chapter 8 (now ${currentChapter})`}
              </p>
            </div>
            <div className="rounded-xl border border-line bg-bg/50 px-3 py-2">
              <p className="text-[9px] tracking-wide text-text3 uppercase">Capstones completed</p>
              <p className="num mt-0.5 text-sm font-semibold text-lavender">
                {paths.filter((path) => path.capstone_completed).length} / {paths.length || 4}
              </p>
            </div>
          </div>
        </div>
      </Panel>

      <div className="grid gap-3 md:grid-cols-2">
        {paths.map((path) => {
          const jobs = jobsByPath.get(path.id) ?? []
          const campJobs = jobs.filter((job) => job.status === 'active' || job.status === 'completed' || job.status === 'choice_required')
          const gateLocked = !pathsUnlocked && !path.active
          return (
            <section
              key={path.id}
              className={cn(
                'relative flex flex-col gap-3 overflow-hidden rounded-panel border bg-surface p-4 shadow-card',
                path.active ? 'border-lavender-dim/40' : path.capstone_completed ? 'border-profit/30' : 'border-line',
              )}
              data-testid="path-card"
              data-path={path.id}
            >
              <div
                aria-hidden
                className="pointer-events-none absolute inset-x-0 top-0 h-24 opacity-35"
                style={{
                  background: path.active
                    ? 'radial-gradient(80% 120% at 10% 0%, rgba(183,167,255,0.45), transparent 70%)'
                    : 'radial-gradient(80% 120% at 10% 0%, rgba(128,108,245,0.28), transparent 70%)',
                }}
              />
              <header className="relative flex items-start justify-between gap-3">
                <div>
                  <div className="flex flex-wrap items-center gap-1.5">
                    <h3 className="font-display text-base font-semibold text-text">{path.name}</h3>
                    {path.active && (
                      <Badge tone="lavender-dim" className="gap-1">
                        <Check className="size-3" aria-hidden /> Active path
                      </Badge>
                    )}
                    {path.capstone_completed && (
                      <Badge tone="profit" className="gap-1">
                        <Award className="size-3" aria-hidden /> Capstone complete
                      </Badge>
                    )}
                  </div>
                  <p className="mt-1 text-xs leading-relaxed text-text2">{path.fantasy}</p>
                </div>
              </header>

              <p className="relative text-[11px] leading-relaxed text-text3">{path.description}</p>

              <div className="grid gap-2 text-[11px]">
                <div className="flex items-start gap-2 rounded-xl border border-line bg-bg/40 px-3 py-2">
                  <Users className="mt-0.5 size-3.5 shrink-0 text-lavender" aria-hidden />
                  <div className="min-w-0">
                    <p className="text-[10px] tracking-wide text-text3 uppercase">Patrons & allies</p>
                    <p className="mt-0.5 text-text2">
                      {path.patrons.map((id) => contactNames[id] ?? humanizeKey(id)).join(' · ')}
                    </p>
                    {path.allies.length > 0 && (
                      <p className="mt-0.5 text-[10px] text-text3">
                        Ally: {path.allies.map((id) => contactNames[id] ?? humanizeKey(id)).join(', ')}
                      </p>
                    )}
                  </div>
                </div>
                <div className="flex items-start gap-2 rounded-xl border border-line bg-bg/40 px-3 py-2">
                  <Shield className="mt-0.5 size-3.5 shrink-0 text-lavender-dim" aria-hidden />
                  <div className="min-w-0">
                    <p className="text-[10px] tracking-wide text-text3 uppercase">Capstone & title</p>
                    <p className="mt-0.5 text-text2">
                      {path.capstone_quest}
                      <span className="text-text3"> · reward title </span>
                      {humanizeKey(path.title_reward)}
                    </p>
                    <Badge tone={path.capstone_completed ? 'profit' : 'outline'} className="mt-1 text-[9px]">
                      {path.capstone_completed ? 'Completed' : 'Not completed'}
                    </Badge>
                  </div>
                </div>
                <div className="flex items-center justify-between gap-2 rounded-xl border border-line bg-bg/40 px-3 py-2">
                  <span className="flex items-center gap-2 text-text2">
                    <Briefcase className="size-3.5 text-warn" aria-hidden />
                    Job board: <span className="num text-text">{jobs.length}</span> job
                    {jobs.length === 1 ? '' : 's'} in pool
                    {campJobs.length > 0 && (
                      <span className="text-[10px] text-text3">
                        ({campJobs.length} active/ready)
                      </span>
                    )}
                  </span>
                  <Button variant="ghost" size="xs" onClick={onOpenJobs}>
                    View jobs
                  </Button>
                </div>
              </div>

              <footer className="relative mt-auto flex flex-wrap items-center justify-between gap-2 border-t border-line pt-3">
                <span className="text-[10px] text-text3">
                  {path.active
                    ? path.capstone_completed
                      ? 'You have completed this path’s capstone.'
                      : 'Your campaign chapters 13–16 follow this path.'
                    : pathsUnlocked
                      ? activePath
                        ? 'Switch freely — progress is preserved.'
                        : 'Declare to focus your capstone and job board.'
                      : `Reach campaign chapter 8 to declare (currently chapter ${currentChapter}).`}
                </span>
                {path.active ? (
                  <Badge tone="lavender-dim">Current</Badge>
                ) : gateLocked ? (
                  <Button
                    variant="secondary"
                    size="sm"
                    disabled
                    leftIcon={<Lock className="size-3.5" />}
                    title="Paths unlock at campaign chapter 8"
                  >
                    Unlocks at chapter 8
                  </Button>
                ) : (
                  <Button
                    variant="primary"
                    size="sm"
                    onClick={() => {
                      setActionError(null)
                      setConfirmPath(path)
                    }}
                  >
                    {activePath ? `Change to ${path.name}` : `Declare ${path.name}`}
                  </Button>
                )}
              </footer>
            </section>
          )
        })}
      </div>

      {paths.length === 0 && (
        <div className="rounded-panel border border-dashed border-line-strong p-8 text-center text-xs text-text3">
          No path definitions are loaded for this world.
        </div>
      )}

      <ConfirmDialog
        open={confirmPath != null}
        onClose={() => {
          if (!declare.isPending) {
            setConfirmPath(null)
          }
        }}
        title={
          activePath
            ? `Change path to ${confirmPath?.name ?? ''}?`
            : `Declare ${confirmPath?.name ?? ''} as your path?`
        }
        description="Path declaration and switching are free. Nothing you have earned is reset."
        confirmLabel={activePath ? 'Change path' : 'Declare path'}
        variant="primary"
        loading={declare.isPending}
        onConfirm={() => {
          if (confirmPath) {
            setActionError(null)
            declare.mutate(confirmPath)
          }
        }}
      >
        {confirmPath && (
          <div className="space-y-2 text-xs leading-relaxed text-text2">
            <div className="rounded-lg border border-profit/25 bg-profit/6 px-3 py-2 text-[11px]">
              <span className="font-semibold text-profit">Preserved:</span> all contact trust, active/completed
              quests, flags, unlocks, inventory, balances, titles and The Vault Files journal.
            </div>
            <div className="rounded-lg border border-line bg-bg/50 px-3 py-2 text-[11px]">
              <span className="font-semibold text-text">Changes:</span> campaign chapters 13–16 and the path job
              board follow <span className="text-text">{confirmPath.name}</span>. Patrons:{' '}
              {confirmPath.patrons.map((id) => contactNames[id] ?? humanizeKey(id)).join(', ')}.
            </div>
            <p className="text-[11px] text-text3">{confirmPath.fantasy}</p>
            {actionError != null && <InlineError error={actionError} />}
          </div>
        )}
      </ConfirmDialog>
    </div>
  )
}
