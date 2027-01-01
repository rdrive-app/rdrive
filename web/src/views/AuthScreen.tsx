import { t } from '@/i18n'
import { ArrowRight, Cloud, ShieldCheck, WarningCircle } from '@phosphor-icons/react'
import { useEffect, useState, type FormEvent } from 'react'
import { api } from '@/api'
import { LanguageSwitch } from '@/components/LanguageSwitch'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import {
  Field,
  FieldDescription,
  FieldGroup,
  FieldLabel,
} from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { Spinner } from '@/components/ui/spinner'
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs'
import type { User } from '@/types'
import { errorMessage } from '@/utils'

interface AuthScreenProps {
  onAuthenticated: (user: User) => void
}

export function AuthScreen({ onAuthenticated }: AuthScreenProps) {
  const [mode, setMode] = useState<'login' | 'setup'>('login')
  const [initialized, setInitialized] = useState<boolean | null>(null)
  const [username, setUsername] = useState('')
  const [password, setPassword] = useState('')
  const [confirm, setConfirm] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')

  useEffect(() => {
    let cancelled = false
    api.get<{ initialized?: boolean }>('/site')
      .then((site) => {
        if (!cancelled) setInitialized(site.initialized !== false)
      })
      .catch(() => {
        if (!cancelled) setInitialized(true)
      })
    return () => {
      cancelled = true
    }
  }, [])

  const setupAvailable = initialized === false
  const isSetup = setupAvailable && mode === 'setup'

  async function submit(event: FormEvent) {
    event.preventDefault()
    setError('')
    if (isSetup && password !== confirm) {
      setError(t('auth.thePasswordsDoNotMatch'))
      return
    }
    setBusy(true)
    try {
      const result = await api.post<{ user: User }>(
        isSetup ? '/auth/initialize' : '/auth/login',
        { username, password },
      )
      onAuthenticated(result.user)
    } catch (cause) {
      setError(errorMessage(cause))
    } finally {
      setBusy(false)
    }
  }

  function changeMode(next: string) {
    setMode(next === 'setup' && setupAvailable ? 'setup' : 'login')
    setError('')
    setConfirm('')
  }

  return (
    <main className="relative flex min-h-dvh flex-col items-center justify-center bg-shell px-4 py-8">
      <div className="absolute right-4 top-4">
        <LanguageSwitch />
      </div>
      <div className="mb-6 flex flex-col items-center gap-2">
        <div className="flex items-center gap-2.5">
          <span className="grid size-10 place-items-center rounded-xl bg-primary text-primary-foreground shadow-sm">
            <Cloud weight="fill" size={23} />
          </span>
          <span className="text-2xl font-semibold tracking-[-0.03em]">RDrive</span>
        </div>
        <p className="text-xs text-muted-foreground">{t('auth.personalCloudWorkspace')}</p>
      </div>

      <section className="w-full max-w-[400px] rounded-2xl border border-border bg-card p-6 shadow-sm sm:p-7">
        {setupAvailable && (
          <Tabs value={mode} onValueChange={changeMode} className="mb-5">
            <TabsList className="grid h-9 w-full grid-cols-2 rounded-full bg-secondary p-1">
              <TabsTrigger value="login" className="rounded-full">
                {[' ', t('auth.signIn'), ' ']}</TabsTrigger>
              <TabsTrigger value="setup" className="rounded-full">
                {[' ', t('auth.setUp'), ' ']}</TabsTrigger>
            </TabsList>
          </Tabs>
        )}

        <div className="mb-5 flex flex-col gap-1">
          <h1 className="text-xl font-semibold tracking-[-0.02em]">
            {isSetup ? t('auth.createOwnerAccount') : t('auth.welcomeBack')}
          </h1>
          <p className="text-sm text-muted-foreground">
            {isSetup
              ? t('auth.createTheInitialOwnerOnFirstDeploymentYourDataStaysYours')
              : t('auth.signInToManageYourFilesPhotosAndDocuments')}
          </p>
        </div>

        <form onSubmit={submit}>
          <FieldGroup className="gap-4">
            <Field>
              <FieldLabel htmlFor="username">{t('auth.username')}</FieldLabel>
              <Input
                id="username"
                className="h-10"
                value={username}
                onChange={(event) => setUsername(event.target.value)}
                autoComplete="username"
                placeholder={t('auth.forExampleWang')}
                minLength={3}
                required
                autoFocus
              />
            </Field>
            <Field>
              <FieldLabel htmlFor="password">{t('auth.password')}</FieldLabel>
              <Input
                id="password"
                className="h-10"
                type="password"
                value={password}
                onChange={(event) => setPassword(event.target.value)}
                autoComplete={isSetup ? 'new-password' : 'current-password'}
                placeholder={isSetup ? t('auth.atLeast8Characters') : t('auth.enterYourPassword')}
                minLength={8}
                required
              />
              {isSetup && <FieldDescription>{t('auth.passwordsAreStoredUsingArgon2idHashing')}</FieldDescription>}
            </Field>
            {isSetup && (
              <Field>
                <FieldLabel htmlFor="confirm">{t('auth.confirmPassword')}</FieldLabel>
                <Input
                  id="confirm"
                  className="h-10"
                  type="password"
                  value={confirm}
                  onChange={(event) => setConfirm(event.target.value)}
                  autoComplete="new-password"
                  placeholder={t('auth.enterYourPasswordAgain')}
                  minLength={8}
                  required
                />
              </Field>
            )}

            {error && (
              <Alert variant="destructive">
                <WarningCircle />
                <AlertTitle>{t('auth.unableToContinue')}</AlertTitle>
                <AlertDescription>{error}</AlertDescription>
              </Alert>
            )}

            <Button type="submit" size="lg" className="h-10 w-full" disabled={busy}>
              {busy ? (
                <>
                  <Spinner data-icon="inline-start" />
                  {[' ', t('auth.pleaseWait'), ' ']}</>
              ) : (
                <>
                  {isSetup ? t('auth.createAndOpenWorkspace') : t('auth.signIn')}
                  <ArrowRight data-icon="inline-end" />
                </>
              )}
            </Button>
          </FieldGroup>
        </form>
      </section>

      <p className="mt-5 flex items-center gap-1.5 text-[11px] text-muted-foreground">
        <ShieldCheck size={14} />
        {[' ', t('auth.cookieSessionRevocableDeviceCredentialsArgon2idPassword'), ' ']}</p>
    </main>
  )
}
