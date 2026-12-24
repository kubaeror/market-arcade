import { Link } from 'react-router-dom'
import { EyeOff, KeyRound, Lock, ShieldCheck } from 'lucide-react'

import type { Contact } from '../../api/types'
import { isApiError } from '../../api/client'
import { formatRateBps } from '../../lib/format'
import { Avatar } from '../ui/Avatar'
import { Badge } from '../ui/Badge'
import { buttonClasses } from '../ui/buttonClasses'
import { Card } from '../ui/Card'

export interface QuietLockedStateProps {
  error: unknown
  cipher: Contact | undefined
}

/** Elegant locked state shown when Cipher's Quiet Desk perk is unavailable. */
export function QuietLockedState({ error, cipher }: QuietLockedStateProps) {
  const code = isApiError(error) ? error.code : null
  const required = isApiError(error) ? error.extra<number>('required') : undefined
  const current = isApiError(error) ? error.extra<number>('current') : undefined
  const trustGate = code === 'trust_too_low'
  const quietPerks = (cipher?.perks ?? []).filter(
    (perk) => perk.id === 'quiet_desk' || perk.feature_tags.includes('quiet_desk'),
  )

  return (
    <div className="space-y-4">
      <Card className="relative overflow-hidden border-lavender/20 p-0">
        <div
          aria-hidden
          className="pointer-events-none absolute inset-0 opacity-80"
          style={{
            background:
              'radial-gradient(80% 120% at 15% 0%, rgba(128,108,245,0.14), transparent 55%), radial-gradient(70% 110% at 90% 20%, rgba(183,167,255,0.10), transparent 60%), linear-gradient(180deg, var(--color-hero-mid) 0%, var(--color-canvas) 100%)',
          }}
        />
        <div className="relative grid gap-6 p-6 lg:grid-cols-[minmax(0,1fr)_360px] lg:p-8">
          <div className="space-y-4">
            <Badge tone="lavender" className="gap-1.5">
              <Lock className="size-3" aria-hidden /> Invite-only desk
            </Badge>
            <div>
              <p className="micro-label text-lavender/80">Quiet Desk</p>
              <h2 className="mt-1 font-display text-2xl font-bold tracking-tight text-text sm:text-3xl">
                Private deals, off the public tape.
              </h2>
              <p className="mt-2 max-w-xl text-sm leading-relaxed text-text2">
                The Quiet Desk is run by Tomasz “Cipher” Nowak. Once Cipher joins your network and unlocks his{' '}
                <span className="font-semibold text-text">Quiet Desk</span> perk, you can trade items and Vault Balance
                against anonymous private counterparties at negotiated percentages of FVM — with no public print,
                no Steam Price impact and no market footprint.
              </p>
            </div>
            <div className="grid gap-2 sm:grid-cols-3">
              {[
                {
                  icon: EyeOff,
                  title: 'No public tape',
                  body: 'Settlements never print on the Global Tape, candles, FVM or public SSE.',
                },
                {
                  icon: ShieldCheck,
                  title: 'Cipher’s cut',
                  body: 'A broker cut on both sides’ FVM falls from 4.0% to 2.0% as trust grows.',
                },
                {
                  icon: KeyRound,
                  title: 'Exposure & leaks',
                  body: 'Large or risky trades raise Exposure. High Exposure risks leaks and cooling-off.',
                },
              ].map((item) => (
                <div key={item.title} className="rounded-card border border-line bg-bg/55 p-3">
                  <item.icon className="size-4 text-lavender" aria-hidden />
                  <p className="mt-2 font-display text-xs font-semibold text-text">{item.title}</p>
                  <p className="mt-1 text-body-lg leading-relaxed text-text3">{item.body}</p>
                </div>
              ))}
            </div>
            <div className="flex flex-wrap items-center gap-2">
              <Link to="/network" className={buttonClasses('primary', 'md')}>
                Open Network to meet Cipher
              </Link>
              <Link to="/quests" className={buttonClasses('secondary', 'md')}>
                View The Vault Files campaign
              </Link>
            </div>
            <p className="text-body-lg leading-relaxed text-text3">
              {trustGate
                ? `Cipher is in your network, but the Quiet Desk perk needs Trust L${required ?? 1} (current L${current ?? 0}). Earn trust through Cipher’s questline and Exchange activity.`
                : 'Cipher is not in your network yet. Progress The Vault Files campaign chapter 7 (“The Quiet Invitation”), or reach the alternative Exchange-volume / net-worth milestones to unlock him.'}
            </p>
          </div>

          <div className="relative">
            <div className="rounded-panel border border-line bg-bg/70 p-4 backdrop-blur">
              <div className="flex items-center gap-3">
                {cipher ? (
                  <Avatar
                    initials={cipher.avatar.initials}
                    color={cipher.avatar.color}
                    accent={cipher.avatar.accent}
                    size="lg"
                    label={cipher.name}
                  />
                ) : (
                  <Avatar initials="CN" color="#3a2c55" accent="#c084fc" size="lg" />
                )}
                <div className="min-w-0">
                  <p className="font-display text-sm font-semibold text-text">
                    {cipher?.name ?? 'Tomasz “Cipher” Nowak'}
                  </p>
                  <p className="text-body-lg text-text2">
                    {cipher?.nickname ? `“${cipher.nickname}” · ` : ''}
                    {cipher?.role ?? 'Private broker; owns the Quiet Desk'}
                  </p>
                  <div className="mt-1.5 flex flex-wrap gap-1">
                    <Badge tone={cipher?.unlocked ? 'lavender-dim' : 'outline'}>
                      {cipher?.unlocked ? `Trust L${cipher.level}` : 'Not in network'}
                    </Badge>
                    {cipher && <Badge tone="lavender">{cipher.xp} trust XP</Badge>}
                  </div>
                </div>
              </div>
              {cipher?.bio && (
                <p className="mt-3 text-body-lg leading-relaxed text-text2">{cipher.bio}</p>
              )}
              <div className="mt-4 space-y-1.5">
                <p className="micro-label text-text3">Quiet Desk perk chain</p>
                {quietPerks.length === 0 ? (
                  <p className="text-body-lg text-text3">
                    Meet Cipher in the Network to reveal his Quiet Desk trust perks.
                  </p>
                ) : (
                  quietPerks.map((perk) => (
                    <div
                      key={`${perk.level}-${perk.id}`}
                      className="flex items-start justify-between gap-2 rounded-inner border border-line bg-surface/70 px-2.5 py-2"
                    >
                      <div className="min-w-0">
                        <p className="truncate text-body-lg font-semibold text-text">{perk.name}</p>
                        <p className="text-micro text-text3">Trust L{perk.level}</p>
                      </div>
                      <div className="shrink-0 text-right">
                        <Badge tone={perk.unlocked ? 'lavender' : 'outline'} className="text-micro">
                          {perk.unlocked ? 'Active' : 'Locked'}
                        </Badge>
                        {perk.params.cut_bps != null && (
                          <p className="num mt-1 text-micro text-text2">
                            {formatRateBps(perk.params.cut_bps, 1)} cut
                          </p>
                        )}
                      </div>
                    </div>
                  ))
                )}
              </div>
            </div>
          </div>
        </div>
      </Card>
    </div>
  )
}
