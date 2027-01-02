import {
  ArrowsClockwise,
  DeviceMobile,
  Key,
  Laptop,
  LockKey,
  ShieldCheck,
  Trash,
} from '@phosphor-icons/react'
import { useEffect, useState, type FormEvent } from 'react'
import { api } from '@/api'
import { useTranslation } from '@/i18n/react'
import type { MessageKey } from '@/i18n'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import { Field, FieldGroup, FieldLabel } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { Separator } from '@/components/ui/separator'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import type { SecurityEventView, SessionView, VaultStatus } from '@/types'
import { errorMessage, formatDate } from '@/utils'

interface AccountSecurityCardProps {
  notify: (message: string, tone?: 'success' | 'error') => void
  onCredentialsChanged?: () => void
}

interface PasswordDraft {
  current: string
  next: string
  confirm: string
}

const EMPTY_PASSWORD: PasswordDraft = { current: '', next: '', confirm: '' }

const EVENT_LABEL: Record<string, MessageKey> = {
  account_initialized: 'security.activityAccountInitialized',
  login_succeeded: 'security.activityLoginSucceeded',
  login_failed: 'security.activityLoginFailed',
  logout: 'security.activityLogout',
  password_changed: 'security.activityPasswordChanged',
  password_change_failed: 'security.activityPasswordChangeFailed',
  reauthentication_failed: 'security.activityReauthenticationFailed',
  sessions_revoked: 'security.activitySessionsRevoked',
  session_revoked: 'security.activitySessionRevoked',
  vault_password_set: 'security.activityVaultPasswordSet',
  vault_password_changed: 'security.activityVaultPasswordChanged',
  vault_password_change_failed: 'security.activityVaultPasswordChangeFailed',
  vault_unlocked: 'security.activityVaultUnlocked',
  vault_unlock_failed: 'security.activityVaultUnlockFailed',
  vault_locked: 'security.activityVaultLocked',
}

export function AccountSecurityCard({
  notify,
  onCredentialsChanged,
}: AccountSecurityCardProps) {
  const { t } = useTranslation()
  const [sessions, setSessions] = useState<SessionView[]>([])
  const [events, setEvents] = useState<SecurityEventView[]>([])
  const [vault, setVault] = useState<VaultStatus | null>(null)
  const [loading, setLoading] = useState(true)
  const [loginPassword, setLoginPassword] = useState<PasswordDraft>(EMPTY_PASSWORD)
  const [vaultPassword, setVaultPassword] = useState<PasswordDraft>(EMPTY_PASSWORD)
  const [revokePassword, setRevokePassword] = useState('')
  const [busy, setBusy] = useState<string | null>(null)

  async function loadSecurity(showSpinner = true) {
    if (showSpinner) setLoading(true)
    try {
      const [sessionResult, eventResult, vaultResult] = await Promise.all([
        api.get<{ items: SessionView[] }>('/auth/sessions'),
        api.get<{ items: SecurityEventView[] }>('/auth/security-events?limit=30'),
        api.get<VaultStatus>('/vault/status'),
      ])
      setSessions(sessionResult.items)
      setEvents(eventResult.items)
      setVault(vaultResult)
    } catch (cause) {
      notify(errorMessage(cause), 'error')
    } finally {
      if (showSpinner) setLoading(false)
    }
  }

  useEffect(() => {
    void loadSecurity()
  }, [])

  const loginReady =
    loginPassword.current.length > 0 &&
    loginPassword.next.length >= 8 &&
    loginPassword.next === loginPassword.confirm
  const vaultReady = vault?.configured
    ? vaultPassword.current.length > 0 &&
      vaultPassword.next.length >= 6 &&
      vaultPassword.next === vaultPassword.confirm
    : vaultPassword.next.length >= 6 && vaultPassword.next === vaultPassword.confirm

  async function changeLoginPassword(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (!loginReady || busy) return
    setBusy('login-password')
    try {
      await api.put('/auth/password', {
        current_password: loginPassword.current,
        new_password: loginPassword.next,
      })
      setLoginPassword(EMPTY_PASSWORD)
      await loadSecurity(false)
      onCredentialsChanged?.()
      notify(t('security.loginPasswordChanged'))
    } catch (cause) {
      notify(errorMessage(cause), 'error')
    } finally {
      setBusy(null)
    }
  }

  async function changeVaultPassword(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (!vaultReady || busy) return
    setBusy('vault-password')
    try {
      if (vault?.configured) {
        await api.put('/vault/password', {
          current_password: vaultPassword.current,
          new_password: vaultPassword.next,
        })
      } else {
        await api.post('/vault/setup', { password: vaultPassword.next })
      }
      setVaultPassword(EMPTY_PASSWORD)
      await loadSecurity(false)
      notify(t(vault?.configured ? 'security.vaultPasswordChanged' : 'security.vaultPasswordSet'))
    } catch (cause) {
      notify(errorMessage(cause), 'error')
    } finally {
      setBusy(null)
    }
  }

  async function revokeSession(session: SessionView) {
    if (session.current || busy) return
    setBusy(session.id)
    try {
      await api.delete(`/auth/sessions/${session.id}`)
      await loadSecurity(false)
      notify(t('security.sessionRevoked'))
    } catch (cause) {
      notify(errorMessage(cause), 'error')
    } finally {
      setBusy(null)
    }
  }

  async function revokeOtherSessions(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (!revokePassword || busy) return
    setBusy('revoke-others')
    try {
      const result = await api.post<{ revoked: number }>('/auth/sessions/revoke-others', {
        current_password: revokePassword,
      })
      setRevokePassword('')
      await loadSecurity(false)
      notify(t('security.otherSessionsRevoked', [result.revoked]))
    } catch (cause) {
      notify(errorMessage(cause), 'error')
    } finally {
      setBusy(null)
    }
  }

  if (loading) {
    return (
      <>
        <Skeleton className="h-64 rounded-xl" />
        <Skeleton className="h-72 rounded-xl" />
      </>
    )
  }

  const otherSessions = sessions.filter((session) => !session.current)
  return (
    <>
      <Card>
        <CardHeader>
          <CardTitle className="flex items-center gap-2">
            <ShieldCheck weight="duotone" />
            {t('security.signInAndVault')}
          </CardTitle>
          <CardDescription>{t('security.passwordsAreHashedWithArgon2id')}</CardDescription>
        </CardHeader>
        <CardContent className="flex flex-col gap-4">
          <form className="rounded-lg border border-border/70 bg-muted/20 p-4 sm:p-5" onSubmit={(event) => void changeLoginPassword(event)}>
            <div className="flex items-start gap-3">
              <span className="grid size-9 shrink-0 place-items-center rounded-lg bg-accent text-accent-foreground">
                <Key weight="fill" />
              </span>
              <div>
                <h3 className="text-sm font-semibold">{t('security.loginPassword')}</h3>
                <p className="text-xs text-muted-foreground">
                  {t('security.changingItSignsOutOtherSessions')}
                </p>
              </div>
            </div>
            <FieldGroup className="mt-4 grid gap-3 sm:grid-cols-3">
              <Field>
                <FieldLabel htmlFor="security-current-password">
                  {t('settings.currentPassword')}
                </FieldLabel>
                <Input
                  id="security-current-password"
                  type="password"
                  autoComplete="current-password"
                  placeholder={t('security.enterCurrentLoginPassword')}
                  value={loginPassword.current}
                  onChange={(event) =>
                    setLoginPassword((draft) => ({ ...draft, current: event.target.value }))
                  }
                />
              </Field>
              <Field>
                <FieldLabel htmlFor="security-new-password">
                  {t('security.newPassword')}
                </FieldLabel>
                <Input
                  id="security-new-password"
                  type="password"
                  autoComplete="new-password"
                  minLength={8}
                  placeholder={t('auth.atLeast8Characters')}
                  value={loginPassword.next}
                  onChange={(event) =>
                    setLoginPassword((draft) => ({ ...draft, next: event.target.value }))
                  }
                />
              </Field>
              <Field>
                <FieldLabel htmlFor="security-confirm-password">
                  {t('auth.confirmPassword')}
                </FieldLabel>
                <Input
                  id="security-confirm-password"
                  type="password"
                  autoComplete="new-password"
                  minLength={8}
                  placeholder={t('auth.enterYourPasswordAgain')}
                  value={loginPassword.confirm}
                  onChange={(event) =>
                    setLoginPassword((draft) => ({ ...draft, confirm: event.target.value }))
                  }
                />
              </Field>
            </FieldGroup>
            <Button type="submit" size="sm" className="mt-4" disabled={!loginReady || busy !== null}>
              {busy === 'login-password' && <Spinner data-icon="inline-start" />}
              {t('security.updateLoginPassword')}
            </Button>
          </form>

          <form className="rounded-lg border border-border/70 bg-muted/20 p-4 sm:p-5" onSubmit={(event) => void changeVaultPassword(event)}>
            <div className="flex items-start gap-3">
              <span className="grid size-9 shrink-0 place-items-center rounded-lg bg-accent text-accent-foreground">
                <LockKey weight="fill" />
              </span>
              <div className="min-w-0 flex-1">
                <div className="flex flex-wrap items-center gap-2">
                  <h3 className="text-sm font-semibold">{t('security.vaultPassword')}</h3>
                  {vault && (
                    <Badge variant="outline">
                      {t(vault.configured ? 'security.configured' : 'security.notConfigured')}
                    </Badge>
                  )}
                </div>
                <p className="text-xs text-muted-foreground">
                  {t('security.independentFromYourLoginPassword')}
                </p>
              </div>
            </div>
            <FieldGroup className="mt-4 grid gap-3 sm:grid-cols-3">
              {vault?.configured && (
                <Field>
                  <FieldLabel htmlFor="vault-current-password">
                    {t('security.currentVaultPassword')}
                  </FieldLabel>
                  <Input
                    id="vault-current-password"
                    type="password"
                    autoComplete="current-password"
                    placeholder={t('security.enterCurrentVaultPassword')}
                    value={vaultPassword.current}
                    onChange={(event) =>
                      setVaultPassword((draft) => ({ ...draft, current: event.target.value }))
                    }
                  />
                </Field>
              )}
              <Field>
                <FieldLabel htmlFor="vault-new-password">{t('security.newPassword')}</FieldLabel>
                <Input
                  id="vault-new-password"
                  type="password"
                  autoComplete="new-password"
                  minLength={6}
                  placeholder={t('vault.atLeast6Characters')}
                  value={vaultPassword.next}
                  onChange={(event) =>
                    setVaultPassword((draft) => ({ ...draft, next: event.target.value }))
                  }
                />
              </Field>
              <Field>
                <FieldLabel htmlFor="vault-confirm-password">
                  {t('auth.confirmPassword')}
                </FieldLabel>
                <Input
                  id="vault-confirm-password"
                  type="password"
                  autoComplete="new-password"
                  minLength={6}
                  placeholder={t('auth.enterYourPasswordAgain')}
                  value={vaultPassword.confirm}
                  onChange={(event) =>
                    setVaultPassword((draft) => ({ ...draft, confirm: event.target.value }))
                  }
                />
              </Field>
            </FieldGroup>
            <Button type="submit" size="sm" variant="outline" className="mt-4" disabled={!vaultReady || busy !== null}>
              {busy === 'vault-password' && <Spinner data-icon="inline-start" />}
              {t(vault?.configured ? 'security.updateVaultPassword' : 'security.setVaultPassword')}
            </Button>
          </form>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <div className="flex items-start justify-between gap-3">
            <div>
              <CardTitle className="flex items-center gap-2">
                <DeviceMobile weight="duotone" />
                {t('security.sessionsAndActivity')}
              </CardTitle>
              <CardDescription>{t('security.reviewSignedInClientsAndRecentChanges')}</CardDescription>
            </div>
            <Button
              type="button"
              variant="ghost"
              size="icon-sm"
              aria-label={t('settings.refresh')}
              onClick={() => void loadSecurity()}
            >
              <ArrowsClockwise />
            </Button>
          </div>
        </CardHeader>
        <CardContent className="flex flex-col gap-6">
          <section aria-labelledby="security-sessions-title" className="flex flex-col gap-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <h3 id="security-sessions-title" className="text-sm font-semibold">
                {t('security.signedInDevices')}
              </h3>
              <Badge variant="secondary">{sessions.length}</Badge>
            </div>
            <div className="overflow-hidden rounded-lg border border-border/60">
              {sessions.map((session, index) => (
                <div
                  key={session.id}
                  className={`flex items-center gap-3 px-3 py-2.5 ${
                    index > 0 ? 'border-t border-border/60' : ''
                  }`}
                >
                  <span className="grid size-8 shrink-0 place-items-center rounded-md bg-muted text-muted-foreground">
                    {session.client_name.includes('mobile') ||
                    session.client_name.includes('Android') ||
                    session.client_name.includes('iOS') ? (
                      <DeviceMobile />
                    ) : (
                      <Laptop />
                    )}
                  </span>
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="truncate text-sm font-medium">{session.client_name}</span>
                      {session.current && (
                        <Badge variant="secondary">{t('security.currentSession')}</Badge>
                      )}
                    </div>
                    <p className="truncate text-xs text-muted-foreground">
                      {t('security.lastActive')} · {formatDate(session.last_seen_at)}
                    </p>
                  </div>
                  {!session.current && (
                    <Button
                      type="button"
                      variant="ghost"
                      size="icon-sm"
                      aria-label={t('security.revokeSession')}
                      disabled={busy !== null}
                      onClick={() => void revokeSession(session)}
                    >
                      {busy === session.id ? <Spinner /> : <Trash />}
                    </Button>
                  )}
                </div>
              ))}
            </div>

            {otherSessions.length > 0 && (
              <form
                className="flex flex-col gap-2 rounded-lg bg-muted/45 p-3 sm:flex-row sm:items-end"
                onSubmit={(event) => void revokeOtherSessions(event)}
              >
                <Field className="min-w-0 flex-1">
                  <FieldLabel htmlFor="security-revoke-password">
                    {t('security.confirmLoginPassword')}
                  </FieldLabel>
                  <Input
                    id="security-revoke-password"
                    type="password"
                    autoComplete="current-password"
                    value={revokePassword}
                    placeholder={t('security.requiredToSignOutOtherDevices')}
                    onChange={(event) => setRevokePassword(event.target.value)}
                  />
                </Field>
                <Button
                  type="submit"
                  size="sm"
                  variant="outline"
                  disabled={!revokePassword || busy !== null}
                >
                  {busy === 'revoke-others' && <Spinner data-icon="inline-start" />}
                  {t('security.signOutOtherDevices')}
                </Button>
              </form>
            )}
          </section>

          <Separator />

          <section aria-labelledby="security-activity-title" className="flex flex-col gap-3">
            <h3 id="security-activity-title" className="text-sm font-semibold">
              {t('security.recentActivity')}
            </h3>
            {events.length === 0 ? (
              <p className="rounded-lg bg-muted/35 px-3 py-5 text-center text-xs text-muted-foreground">
                {t('security.noRecentActivity')}
              </p>
            ) : (
              <div className="flex max-h-72 flex-col overflow-y-auto pr-1">
                {events.map((event, index) => (
                  <div
                    key={event.id}
                    className={`flex items-start gap-3 py-2 ${
                      index > 0 ? 'border-t border-border/50' : ''
                    }`}
                  >
                    <span
                      className={`mt-1.5 size-1.5 shrink-0 rounded-full ${
                        event.kind.includes('failed')
                          ? 'bg-destructive'
                          : 'bg-muted-foreground/50'
                      }`}
                    />
                    <div className="min-w-0 flex-1">
                      <p className="text-sm">
                        {EVENT_LABEL[event.kind] ? t(EVENT_LABEL[event.kind]) : event.kind}
                      </p>
                      <p className="truncate text-xs text-muted-foreground">
                        {event.client_name} · {formatDate(event.created_at)}
                      </p>
                    </div>
                  </div>
                ))}
              </div>
            )}
          </section>
        </CardContent>
      </Card>
    </>
  )
}
