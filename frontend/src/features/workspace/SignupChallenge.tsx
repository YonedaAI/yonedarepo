import { useEffect, useRef, useState } from 'react';

type Turnstile = {
  render(
    element: HTMLElement,
    options: {
      sitekey: string;
      action: string;
      size: string;
      theme: string;
      callback: (token: string) => void;
      'expired-callback': () => void;
      'error-callback': () => void;
    },
  ): string;
  remove(id: string): void;
};
declare global {
  interface Window {
    turnstile?: Turnstile;
  }
}
let loading: Promise<Turnstile> | undefined;
function load(): Promise<Turnstile> {
  if (window.turnstile) return Promise.resolve(window.turnstile);
  if (loading) return loading;
  loading = new Promise<Turnstile>((resolve, reject) => {
    const script = document.createElement('script');
    script.src = 'https://challenges.cloudflare.com/turnstile/v0/api.js?render=explicit';
    script.async = true;
    script.onload = () =>
      window.turnstile ? resolve(window.turnstile) : reject(new Error('Unavailable'));
    script.onerror = () => {
      script.remove();
      reject(new Error('Unavailable'));
    };
    document.head.append(script);
  }).catch((e) => {
    loading = undefined;
    throw e;
  });
  return loading;
}

/** Each form owns its widget; unmount and every submission discard its token. */
export function SignupChallenge({
  sitekey,
  attempt,
  onToken,
}: {
  sitekey: string | null;
  attempt: number;
  onToken: (token: string) => void;
}) {
  return <ChallengeRetry key={attempt} sitekey={sitekey} onToken={onToken} />;
}

function ChallengeRetry({
  sitekey,
  onToken,
}: {
  sitekey: string | null;
  onToken: (token: string) => void;
}) {
  const [retry, setRetry] = useState(0);
  return (
    <ChallengeWidget
      key={retry}
      sitekey={sitekey}
      onToken={onToken}
      onRetry={() => setRetry((n) => n + 1)}
    />
  );
}

function ChallengeWidget({
  sitekey,
  onToken,
  onRetry,
}: {
  sitekey: string | null;
  onToken: (token: string) => void;
  onRetry: () => void;
}) {
  const container = useRef<HTMLElement>(null);
  const callback = useRef(onToken);
  callback.current = onToken;
  const [failed, setFailed] = useState(false);
  const [compact, setCompact] = useState<boolean | null>(null);
  useEffect(() => {
    const element = container.current;
    if (!element) return;
    const measure = () => setCompact(element.clientWidth < 300);
    const observer = new ResizeObserver(measure);
    measure();
    observer.observe(element);
    return () => observer.disconnect();
  }, []);
  useEffect(() => {
    let live = true;
    let widget: string | undefined;
    let api: Turnstile | undefined;
    callback.current('');
    setFailed(false);
    if (compact === null) return;
    if (!sitekey) {
      setFailed(true);
      return;
    }
    load()
      .then((turnstile) => {
        if (!live || !container.current) return;
        api = turnstile;
        widget = turnstile.render(container.current, {
          sitekey,
          action: 'signup',
          size: compact ? 'compact' : 'flexible',
          theme: 'auto',
          callback: (token) => {
            if (live) {
              setFailed(false);
              callback.current(token);
            }
          },
          'expired-callback': () => live && callback.current(''),
          'error-callback': () => {
            if (live) {
              callback.current('');
              setFailed(true);
            }
          },
        });
      })
      .catch(() => live && setFailed(true));
    return () => {
      live = false;
      if (widget !== undefined) api?.remove(widget);
    };
  }, [sitekey, compact]);
  return (
    <div className="signup-challenge">
      <section ref={container} aria-label="Account security check" />
      {failed && (
        <p role="alert">
          The security check is unavailable.{' '}
          <button type="button" className="text-button" onClick={onRetry}>
            Retry
          </button>
        </p>
      )}
    </div>
  );
}
